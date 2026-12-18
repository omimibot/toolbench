package vault

import (
	"bytes"
	"crypto/hmac"
	"encoding/hex"
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"time"

	"github.com/omimibot/toolbench/internal/auth2fa"
)

var ErrSession = errors.New("vault locked or session expired")
var busy = errors.New("unlock busy or rate limited, try again later")
var missing = errors.New("account not found")

type Manager struct {
	mu               sync.Mutex
	path             string
	rounds           int
	now              func() time.Time
	env              Envelope
	key              []byte
	accounts         []auth2fa.Account
	notes            []Note
	token            string
	idle, end, retry time.Time
	timer            *time.Timer
	delay            time.Duration
	closed           bool
}

func New(path string) (*Manager, error) {
	m := &Manager{path: path, rounds: minimum, now: time.Now}
	if path != "" {
		e, err := read(path)
		if err == nil {
			m.env = e
		} else if !errors.Is(err, os.ErrNotExist) {
			return nil, err
		}
	}
	return m, nil
}

func (m *Manager) State() string {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.expire()
	if m.env.Version == 0 {
		return "uninitialized"
	}
	if m.key == nil {
		return "locked"
	}
	return "unlocked"
}

func (m *Manager) wipe() {
	if m.timer != nil {
		m.timer.Stop()
	}
	clear(m.key)
	m.key = nil
	m.token = ""
	for _, a := range m.accounts {
		clear(a.Secret)
	}
	m.accounts = nil
	clear(m.notes)
	m.notes = nil
}

func (m *Manager) Close() {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.closed = true
	m.wipe()
}

func (m *Manager) expire() {
	if m.key == nil {
		return
	}
	now := m.now()
	if !now.Before(m.idle) || !now.Before(m.end) {
		m.wipe()
		return
	}
	d := min(m.idle.Sub(now), m.end.Sub(now))
	if m.timer == nil {
		m.timer = time.AfterFunc(d, func() { m.mu.Lock(); defer m.mu.Unlock(); m.expire() })
	} else {
		m.timer.Reset(d)
	}
}

func (m *Manager) check(token string, active bool) error {
	m.expire()
	if m.key == nil || !hmac.Equal([]byte(token), []byte(m.token)) {
		return ErrSession
	}
	if active {
		m.idle = m.now().Add(5 * time.Minute)
	}
	return nil
}

func (m *Manager) Check(token string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.check(token, true)
}

func (m *Manager) Lock(token string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, false); err != nil {
		return err
	}
	m.wipe()
	return nil
}

func (m *Manager) save(e Envelope, key []byte, list []auth2fa.Account) error {
	return m.savePayload(e, key, payload{list, m.notes})
}

func (m *Manager) savePayload(e Envelope, key []byte, data payload) error {
	p, err := data.encode()
	if err != nil {
		return err
	}
	defer clear(p)
	e.Payload = e.seal(key, p)
	if err = persist(m.path, m.env, e); err != nil {
		return errors.New("cannot save vault")
	}
	m.env = e
	m.accounts = data.Accounts
	m.notes = data.Notes
	// A failed directory sync leaves the rename visible. Fail closed.
	if m.path != "" && runtime.GOOS != "windows" {
		dir, err := os.Open(filepath.Dir(m.path))
		if err == nil {
			err = dir.Sync()
			dir.Close()
		}
		if err != nil {
			m.wipe()
			return errors.New("cannot sync vault directory")
		}
	}
	return nil
}

func (m *Manager) authorizedPassword(p string) error {
	if m.closed || m.now().Before(m.retry) {
		return busy
	}
	if len(p) == 0 || len(p) > 1024 {
		return errors.New("password must be 1–1024 bytes")
	}
	return nil
}

func (m *Manager) failed() error {
	m.delay = min(time.Minute, max(time.Second, m.delay*2))
	m.retry = m.now().Add(m.delay)
	return invalid
}

// All KDF operations use TryLock to reject concurrent work instead of queuing it.
func (m *Manager) Init(password string) error {
	if !m.mu.TryLock() {
		return busy
	}
	defer m.mu.Unlock()
	if m.env.Version != 0 {
		return errors.New("already initialized")
	}
	if err := m.authorizedPassword(password); err != nil {
		return err
	}
	key := random(32)
	defer clear(key)
	return m.save(wrap(password, key, m.rounds), key, []auth2fa.Account{})
}

func (m *Manager) Unlock(password string) (string, error) {
	if !m.mu.TryLock() {
		return "", busy
	}
	defer m.mu.Unlock()
	if err := m.authorizedPassword(password); err != nil {
		return "", err
	}
	key, data, err := m.env.decrypt(password, m.rounds)
	if err != nil {
		return "", m.failed()
	}
	m.wipe()
	m.delay = 0
	m.key = key
	m.accounts = data.Accounts
	m.notes = data.Notes
	m.token = hex.EncodeToString(random(32))
	m.idle = m.now().Add(5 * time.Minute)
	m.end = m.now().Add(30 * time.Minute)
	m.expire()
	return m.token, nil
}

func (m *Manager) Change(token, password, next string) error {
	if !m.mu.TryLock() {
		return busy
	}
	defer m.mu.Unlock()
	if err := m.check(token, true); err != nil {
		return err
	}
	for _, p := range []string{password, next} {
		if err := m.authorizedPassword(p); err != nil {
			return err
		}
	}
	key, data, err := m.env.decrypt(password, m.rounds)
	if err != nil {
		return m.failed()
	}
	defer clear(key)
	for _, a := range data.Accounts {
		clear(a.Secret)
	}
	m.delay = 0
	return m.save(wrap(next, m.key, m.rounds), m.key, m.accounts)
}

func (m *Manager) Restore(token, password string, e Envelope) error {
	if !m.mu.TryLock() {
		return busy
	}
	defer m.mu.Unlock()
	if m.env.Version != 0 {
		if err := m.check(token, true); err != nil {
			return err
		}
	}
	if err := m.authorizedPassword(password); err != nil {
		return err
	}
	key, data, err := e.decrypt(password, m.rounds)
	if err != nil {
		return m.failed()
	}
	defer clear(key)
	m.wipe()
	m.delay = 0
	defer m.wipe()
	return m.savePayload(e, key, data)
}

func (m *Manager) Export(token string) (Envelope, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, true); err != nil {
		return Envelope{}, err
	}
	e := m.env
	e.Salt = bytes.Clone(e.Salt)
	e.Payload = bytes.Clone(e.Payload)
	e.Wrapped = bytes.Clone(e.Wrapped)
	return e, nil
}

type Entry struct {
	auth2fa.Account
	Code string `json:"code,omitempty"`
}

func (m *Manager) Codes(token string) (int64, []Entry, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, false); err != nil {
		return 0, nil, err
	}
	t := m.now().Unix()
	out := make([]Entry, len(m.accounts))
	for i, a := range m.accounts {
		if a.Kind != "hotp" {
			out[i].Code = a.Code(t)
		}
		a.Secret = nil
		out[i].Account = a
	}
	return t, out, nil
}

func (m *Manager) Add(token string, list []auth2fa.Account) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, true); err != nil {
		return err
	}
	if len(list) == 0 || len(m.accounts)+len(list) > 2000 {
		return auth2fa.ErrInvalid
	}
	next := append([]auth2fa.Account{}, m.accounts...)
	for _, a := range list {
		if err := a.Validate(); err != nil {
			return err
		}
		a.ID = hex.EncodeToString(random(16))
		a.Secret = append([]byte(nil), a.Secret...)
		next = append(next, a)
	}
	return m.save(m.env, m.key, next)
}

func (m *Manager) find(token, id string) (int, error) {
	if err := m.check(token, true); err != nil {
		return 0, err
	}
	for i, a := range m.accounts {
		if a.ID == id {
			return i, nil
		}
	}
	return 0, missing
}

func (m *Manager) URI(token, id string) (string, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	i, e := m.find(token, id)
	if e != nil {
		return "", e
	}
	return m.accounts[i].URI(), nil
}

func (m *Manager) Delete(token, id string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	i, e := m.find(token, id)
	if e != nil {
		return e
	}
	next := append([]auth2fa.Account{}, m.accounts[:i]...)
	secret := m.accounts[i].Secret
	if e = m.save(m.env, m.key, append(next, m.accounts[i+1:]...)); e == nil {
		clear(secret)
	}
	return e
}

func (m *Manager) Next(token, id string) (string, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	i, e := m.find(token, id)
	if e != nil {
		return "", e
	}
	a := m.accounts[i]
	if a.Kind != "hotp" || a.Counter == ^uint64(0) {
		return "", auth2fa.ErrInvalid
	}
	next := append([]auth2fa.Account{}, m.accounts...)
	next[i].Counter++
	if e = m.save(m.env, m.key, next); e != nil {
		return "", e
	}
	return a.Code(0), nil
}
