// Package vault manages an encrypted, single-user authenticator store.
package vault

import (
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
)

const minimum = 600000
const maxSize = 4 << 20

var invalid = errors.New("incorrect password or damaged vault")

type header struct {
	Version    int    `json:"version"`
	Iterations int    `json:"iterations"`
	Salt       []byte `json:"salt"`
}

type Envelope struct {
	header
	Wrapped []byte `json:"wrapped"`
	Payload []byte `json:"payload"`
}

func random(n int) []byte {
	b := make([]byte, n)
	if _, e := rand.Read(b); e != nil {
		panic(e)
	}
	return b
}

// PBKDF2-HMAC-SHA256 for one 32-byte output block.
func derive(password string, h header) []byte {
	mac := hmac.New(sha256.New, []byte(password))
	mac.Write(h.Salt)
	mac.Write([]byte{0, 0, 0, 1})
	u := mac.Sum(nil)
	defer clear(u)
	key := bytes.Clone(u)
	for i := 1; i < h.Iterations; i++ {
		mac.Reset()
		mac.Write(u)
		u = mac.Sum(u[:0])
		for j, b := range u {
			key[j] ^= b
		}
	}
	return key
}

func gcm(key []byte) cipher.AEAD {
	b, _ := aes.NewCipher(key)
	a, _ := cipher.NewGCM(b)
	return a
}
func (h header) seal(key, p []byte) []byte {
	a := gcm(key)
	nonce := random(a.NonceSize())
	aad, _ := json.Marshal(h)
	return a.Seal(nonce, nonce, p, aad)
}

func (h header) open(key, p []byte) ([]byte, error) {
	a := gcm(key)
	aad, _ := json.Marshal(h)
	n := a.NonceSize()
	return a.Open(nil, p[:n], p[n:], aad)
}

func wrap(password string, key []byte, rounds int) Envelope {
	h := header{1, rounds, random(16)}
	k := derive(password, h)
	defer clear(k)
	return Envelope{header: h, Wrapped: h.seal(k, key)}
}

func (e Envelope) decrypt(password string, floor int) ([]byte, payload, error) {
	if e.Version != 1 || len(e.Salt) != 16 || e.Iterations < floor || e.Iterations > 2000000 || len(e.Wrapped) != 60 || len(e.Payload) < 28 || len(e.Payload) > maxSize {
		return nil, payload{}, invalid
	}
	k := derive(password, e.header)
	defer clear(k)
	key, err := e.open(k, e.Wrapped)
	if err != nil {
		return nil, payload{}, invalid
	}
	p, err := e.open(key, e.Payload)
	defer clear(p)
	var data payload
	if err != nil || data.decode(p) != nil || len(data.Accounts) > 2000 {
		clear(key)
		return nil, payload{}, invalid
	}
	ids := map[string]bool{}
	for i := range data.Accounts {
		a := &data.Accounts[i]
		if a.ID == "" || ids[a.ID] || a.Validate() != nil {
			clear(key)
			return nil, payload{}, invalid
		}
		ids[a.ID] = true
	}
	return key, data, nil
}

func read(path string) (Envelope, error) {
	var e Envelope
	st, err := os.Lstat(path)
	if err != nil {
		return e, err
	}
	if !st.Mode().IsRegular() {
		return e, invalid
	}
	f, err := os.Open(path)
	if err != nil {
		return e, err
	}
	defer f.Close()
	if current, err := f.Stat(); err != nil || !os.SameFile(st, current) {
		return e, invalid
	}
	b, err := io.ReadAll(io.LimitReader(f, maxSize+1))
	if err != nil || len(b) > maxSize || json.Unmarshal(b, &e) != nil || e.Version != 1 {
		return e, invalid
	}
	return e, nil
}

func persist(path string, previous, e Envelope) error {
	b, err := json.Marshal(e)
	if err != nil || len(b) > maxSize {
		return errors.New("vault capacity exceeded")
	}
	if path == "" {
		return nil
	}
	dir := filepath.Dir(path)
	if err = os.MkdirAll(dir, 0700); err != nil {
		return err
	}
	lock, err := writeLock(path + ".lock")
	if err != nil {
		return err
	}
	defer lock.Close()
	// Reject stale snapshots, including competing HOTP advances.
	current, err := read(path)
	if previous.Version == 0 {
		if !errors.Is(err, os.ErrNotExist) {
			return errors.New("vault already exists")
		}
	} else if err != nil || !bytes.Equal(current.Payload, previous.Payload) || !bytes.Equal(current.Wrapped, previous.Wrapped) || !bytes.Equal(current.Salt, previous.Salt) || current.Iterations != previous.Iterations {
		return errors.New("vault changed on disk")
	}
	f, err := os.CreateTemp(dir, ".vault-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if _, err = f.Write(b); err == nil {
		err = f.Sync()
	}
	if closeErr := f.Close(); err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	// Go uses MoveFileEx with REPLACE_EXISTING on Windows.
	return os.Rename(f.Name(), path)
}
