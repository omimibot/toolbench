// Package lanshare owns the temporary LAN listener and its private credentials.
package lanshare

import (
	"context"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"math/big"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"sync"
	"time"
)

type Config struct {
	Interface string   `json:"interface"`
	Paths     []string `json:"paths"`
	Allow     bool     `json:"allow_upload"`
	Receive   string   `json:"receive_dir"`
	TTL       int      `json:"ttl_minutes"`
	Limit     int64    `json:"max_upload_mb"`
	Discover  bool     `json:"discoverable"`
}

type File struct {
	ID, Name string
	Bytes    int64
	Folder   bool
}

type Transfer struct {
	Time                time.Time
	Direction, IP, Name string
	Bytes               int64
	Status              string
}

type State struct {
	Interfaces, URLs                []string
	Active, Allow, Discover, Locked bool
	PIN, Inbox                      string
	Expires, PINExpires             time.Time
	Files, Received                 []File
	Log                             []Transfer
	Peers                           []Peer
	Limit                           int64
}

type Manager struct {
	mu      sync.Mutex
	ctx     context.Context
	current *session
	staged  []item
	temp    string
	last    State
	closed  bool
}

type session struct {
	mu                 sync.Mutex
	state              State
	id, secret         string
	tokens             map[string]bool
	bad                map[string][]time.Time
	failures           int
	items              map[string]item
	server             *http.Server
	cancel             context.CancelFunc
	ctx                context.Context
	downloads, uploads chan struct{}
	peers              map[string]Peer
}

func New(ctx context.Context) *Manager {
	m := &Manager{ctx: ctx}
	if ctx.Done() != nil {
		context.AfterFunc(ctx, m.Close)
	}
	return m
}

func random(n int) string {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		panic(err)
	}
	return hex.EncodeToString(b)
}

func interfaces() []string {
	out := []string{"127.0.0.1"}
	all, _ := net.Interfaces()
	for _, i := range all {
		if i.Flags&net.FlagUp == 0 || i.Flags&net.FlagLoopback != 0 {
			continue
		}
		addresses, _ := i.Addrs()
		for _, a := range addresses {
			ip, _, _ := net.ParseCIDR(a.String())
			if ip.To4() != nil && !ip.IsLoopback() && !ip.IsUnspecified() {
				out = append(out, ip.String())
			}
		}
	}
	return out
}

func (m *Manager) Status() State {
	m.mu.Lock()
	defer m.mu.Unlock()
	st := m.last
	if s := m.current; s != nil {
		s.mu.Lock()
		defer s.mu.Unlock()
		st = s.state
		st.Log = append([]Transfer(nil), st.Log...)
		for id, p := range s.peers {
			if time.Since(p.seen) > 12*time.Second {
				delete(s.peers, id)
			} else {
				st.Peers = append(st.Peers, p)
			}
		}
	} else {
		for _, f := range m.staged {
			st.Files = append(st.Files, f.File)
		}
	}
	st.Interfaces = interfaces()
	return st
}

func (s *session) rotate() {
	for {
		n, e := rand.Int(rand.Reader, big.NewInt(1000000))
		if e != nil {
			panic(e)
		}
		pin := fmt.Sprintf("%06d", n)
		if pin != s.state.PIN {
			s.state.PIN = pin
			break
		}
	}
	s.state.PINExpires = time.Now().Add(2 * time.Minute)
	s.state.Locked = false
	s.failures = 0
	s.bad = make(map[string][]time.Time)
}

func (m *Manager) Rotate() error {
	m.mu.Lock()
	defer m.mu.Unlock()
	s := m.current
	if s == nil {
		return errors.New("no active session")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.rotate()
	return nil
}

func (s *session) add(f item) { s.items[f.ID] = f; s.state.Files = append(s.state.Files, f.File) }

func (m *Manager) Start(c Config) error {
	if c.TTL == 0 {
		c.TTL = 15
	}
	if c.Limit == 0 {
		c.Limit = 1024
	}
	if c.TTL < 5 || c.TTL > 120 || c.Limit < 1 || c.Limit > 1<<40 {
		return errors.New("invalid duration or upload limit")
	}
	if c.Interface == "" {
		c.Interface = "127.0.0.1"
	}
	ips := interfaces()
	if c.Interface != "0.0.0.0" {
		found := false
		for _, ip := range ips {
			if ip == c.Interface {
				found = true
			}
		}
		if !found {
			return errors.New("choose an available IPv4 address")
		}
		ips = []string{c.Interface}
	} else if len(ips) > 1 {
		// Prefer a reachable QR URL for phones when all interfaces are selected.
		ips = append(ips[1:], ips[0])
	}
	var files []item
	for _, p := range c.Paths {
		f, e := snapshot(p)
		if e != nil {
			return e
		}
		files = append(files, f)
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.current != nil || m.closed || m.ctx.Err() != nil {
		return errors.New("share unavailable or already active")
	}
	l, e := net.Listen("tcp4", net.JoinHostPort(c.Interface, "0"))
	if e != nil {
		return e
	}
	s := &session{
		id: random(16), secret: random(32),
		tokens: map[string]bool{}, items: map[string]item{}, peers: map[string]Peer{},
		downloads: make(chan struct{}, 4), uploads: make(chan struct{}, 2),
	}
	s.state = State{Active: true, Allow: c.Allow, Discover: c.Discover, Limit: c.Limit, Expires: time.Now().Add(time.Duration(c.TTL) * time.Minute)}
	if c.Allow {
		if !filepath.IsAbs(c.Receive) || filepath.Clean(c.Receive) != c.Receive {
			l.Close()
			return errors.New("choose an absolute inbox directory")
		}
		s.state.Inbox = filepath.Join(c.Receive, "session-"+s.id)
		if e = os.MkdirAll(c.Receive, 0700); e == nil {
			e = checkPath(c.Receive)
		}
		if e == nil {
			e = os.Mkdir(s.state.Inbox, 0700)
		}
		if e != nil {
			l.Close()
			return e
		}
	}
	for _, ip := range ips {
		s.state.URLs = append(s.state.URLs, fmt.Sprintf("http://%s:%d", ip, l.Addr().(*net.TCPAddr).Port))
	}
	for _, f := range append(files, m.staged...) {
		s.add(f)
	}
	m.staged = nil
	m.current = s
	s.rotate()
	s.ctx, s.cancel = context.WithDeadline(m.ctx, s.state.Expires)
	s.server = &http.Server{
		Handler: s.handler(), ReadHeaderTimeout: 5 * time.Second,
		IdleTimeout: 30 * time.Second, MaxHeaderBytes: 16384,
		BaseContext: func(net.Listener) context.Context { return s.ctx },
	}
	go func() { s.server.Serve(l); s.cancel() }()
	go func() {
		<-s.ctx.Done()
		m.mu.Lock()
		defer m.mu.Unlock()
		if m.current == s {
			m.stop()
		}
	}()
	if c.Discover {
		go s.discover()
	}
	return nil
}

func (m *Manager) Close() { m.mu.Lock(); defer m.mu.Unlock(); m.closed = true; m.stop() }

func (m *Manager) Stop() { m.mu.Lock(); defer m.mu.Unlock(); m.stop() }

func (m *Manager) stop() {
	if s := m.current; s != nil {
		s.cancel()
		s.server.Close()
		s.mu.Lock()
		s.tokens = nil
		s.secret = ""
		m.last = State{Received: s.state.Received, Inbox: s.state.Inbox, Log: s.state.Log}
		s.mu.Unlock()
		m.current = nil
	}
	if m.temp != "" {
		os.RemoveAll(m.temp)
		m.temp = ""
	}
	m.staged = nil
}

func (s *session) key(token string) string {
	h := hmac.New(sha256.New, []byte(s.secret))
	h.Write([]byte(token))
	return string(h.Sum(nil))
}

func (m *Manager) Stage(name string, r io.Reader) error {
	if !safeName(name) {
		return errors.New("invalid filename")
	}
	m.mu.Lock()
	if m.closed {
		m.mu.Unlock()
		return errors.New("closed")
	}
	if m.temp == "" {
		dir, e := os.MkdirTemp("", "toolbench-share-")
		if e != nil {
			m.mu.Unlock()
			return e
		}
		m.temp = dir
	}
	dir, s := m.temp, m.current
	m.mu.Unlock()
	path, _, e := save(dir, r)
	if e != nil {
		return e
	}
	f, e := snapshot(path)
	m.mu.Lock()
	defer m.mu.Unlock()
	if e != nil || dir != m.temp || s != m.current {
		os.Remove(path)
		return errors.New("staging interrupted")
	}
	f.Name = name
	if s != nil {
		s.mu.Lock()
		s.add(f)
		s.mu.Unlock()
	} else {
		m.staged = append(m.staged, f)
	}
	return nil
}
