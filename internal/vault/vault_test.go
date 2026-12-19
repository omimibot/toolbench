package vault

import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"testing"
	"time"

	"github.com/omimibot/toolbench/internal/auth2fa"
)

func fast(t *testing.T, path string) *Manager {
	t.Helper()
	m, e := New(path)
	if e != nil {
		t.Fatal(e)
	}
	m.rounds = 4
	t.Cleanup(m.Close)
	return m
}

func must(t *testing.T, e error) {
	t.Helper()
	if e != nil {
		t.Fatal(e)
	}
}

func unlock(t *testing.T, m *Manager) string {
	t.Helper()
	s, e := m.Unlock("test")
	must(t, e)
	return s
}

func TestDerive(t *testing.T) {
	if fmt.Sprintf("%x", derive("password", header{1, 2, []byte("salt")})) != "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43" {
		t.Fatal("PBKDF2")
	}
	m, _ := New("")
	if m.rounds < 600000 {
		t.Fatal("floor")
	}
}

func TestBackoffAndLifetime(t *testing.T) {
	m := fast(t, "")
	now := time.Now()
	m.now = func() time.Time { return now }
	if m.State() != "uninitialized" {
		t.Fatal()
	}
	must(t, m.Init("test"))
	if m.State() != "locked" {
		t.Fatal()
	}
	for i := 0; i < 3; i++ {
		if _, e := m.Unlock("bad"); e != invalid {
			t.Fatal(e)
		}
		if _, e := m.Unlock("test"); e != busy {
			t.Fatal(e)
		}
		now = now.Add(time.Second << i)
	}
	s := unlock(t, m)
	key := m.key
	for i := 1; i <= 5; i++ {
		now = now.Add(time.Minute)
		_, _, e := m.Codes(s)
		if (e != nil) != (i == 5) {
			t.Fatal(i, e)
		}
	}
	if !bytes.Equal(key, make([]byte, 32)) {
		t.Fatal("key retained")
	}
	s = unlock(t, m)
	for i := 0; i < 7; i++ {
		now = now.Add(4 * time.Minute)
		must(t, m.Check(s))
	}
	now = now.Add(2 * time.Minute)
	if m.State() != "locked" {
		t.Fatal("absolute cap")
	}
}

func TestPersistence(t *testing.T) {
	path := filepath.Join(t.TempDir(), "vault", "vault.json")
	m := fast(t, path)
	must(t, m.Init("test"))
	s := unlock(t, m)
	must(t, m.Add(s, []auth2fa.Account{{Kind: "hotp", Name: "sensitive", Secret: []byte("12345678901234567890")}, {Name: "other", Secret: []byte("12345")}}))
	_, a, e := m.Codes(s)
	must(t, e)
	id := a[0].ID
	if a[0].Code != "" || a[0].Secret != nil || a[1].Code == "" {
		t.Fatal("poll")
	}
	uri, e := m.URI(s, id)
	must(t, e)
	if _, e = auth2fa.Parse(uri); e != nil {
		t.Fatal(e)
	}
	original := m.path
	m.path = filepath.Join(path, "bad")
	if c, e := m.Next(s, id); e == nil || c != "" {
		t.Fatal("failed write returned code")
	}
	m.path = original
	c, e := m.Next(s, id)
	must(t, e)
	if c != "755224" {
		t.Fatal(c)
	}
	b, e := os.ReadFile(path)
	must(t, e)
	if bytes.Contains(b, []byte("sensitive")) {
		t.Fatal("plaintext")
	}
	if runtime.GOOS != "windows" {
		for p, mode := range map[string]os.FileMode{path: 0600, filepath.Dir(path): 0700} {
			st, e := os.Stat(p)
			must(t, e)
			if st.Mode().Perm() != mode {
				t.Fatal(st.Mode())
			}
		}
	}
	m.Close()
	m = fast(t, path)
	s = unlock(t, m)
	c, e = m.Next(s, id)
	must(t, e)
	if c != "287082" {
		t.Fatal(c)
	}
	must(t, m.Delete(s, id))
	if _, e = m.Next(s, id); e == nil {
		t.Fatal("deleted")
	}
	must(t, os.WriteFile(path, b[:len(b)/2], 0600))
	if _, e := New(path); e == nil {
		t.Fatal("corrupt file")
	}
}

func TestBackupChangeTamper(t *testing.T) {
	m := fast(t, "")
	must(t, m.Init("test"))
	s := unlock(t, m)
	backup, e := m.Export(s)
	must(t, e)
	key := bytes.Clone(m.key)
	must(t, m.Change(s, "test", "new"))
	must(t, m.Lock(s))
	if _, e = m.Unlock("test"); e == nil {
		t.Fatal("old password")
	}
	m.retry = time.Time{}
	s, e = m.Unlock("new")
	must(t, e)
	if !bytes.Equal(key, m.key) {
		t.Fatal("DEK replaced")
	}
	must(t, m.Restore(s, "test", backup))
	if m.State() != "locked" {
		t.Fatal()
	}
	s = unlock(t, m)
	for _, damage := range []func(*Envelope){
		func(e *Envelope) { e.Version++ }, func(e *Envelope) { e.Salt[0] ^= 1 }, func(e *Envelope) { e.Iterations++ }, func(e *Envelope) { e.Iterations = 1 }, func(e *Envelope) { e.Iterations = 2000001 }, func(e *Envelope) { e.Wrapped[12] ^= 1 }, func(e *Envelope) { e.Payload[0] ^= 1 }, func(e *Envelope) { e.Payload = nil }} {
		b := backup
		b.Salt = bytes.Clone(b.Salt)
		b.Payload = bytes.Clone(b.Payload)
		b.Wrapped = bytes.Clone(b.Wrapped)
		damage(&b)
		if e = m.Restore(s, "test", b); e != invalid {
			t.Fatal(e)
		}
		m.retry = time.Time{}
		must(t, m.Check(s))
	}
}

func TestLockRace(t *testing.T) {
	m := fast(t, "")
	must(t, m.Init("test"))
	s := unlock(t, m)
	var wg sync.WaitGroup
	for i := 0; i < 30; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			m.Codes(s)
			m.Add(s, []auth2fa.Account{{Name: "x", Secret: []byte("test")}})
			m.Lock(s)
		}()
	}
	wg.Wait()
	if m.State() != "locked" {
		t.Fatal()
	}
	next := unlock(t, m)
	if next == s || m.Check(s) != ErrSession {
		t.Fatal("stale token")
	}
	m.Close()
	if m.Check(next) != ErrSession {
		t.Fatal("shutdown")
	}
}

func TestCompetingWriters(t *testing.T) {
	path := filepath.Join(t.TempDir(), "vault.json")
	m := fast(t, path)
	must(t, m.Init("test"))
	s := unlock(t, m)
	must(t, m.Add(s, []auth2fa.Account{{Kind: "hotp", Name: "example", Secret: []byte("secret")}}))
	id := m.accounts[0].ID
	other := fast(t, path)
	second := unlock(t, other)
	_, err := m.Next(s, id)
	must(t, err)
	if code, e := other.Next(second, id); e == nil || code != "" {
		t.Fatal("stale HOTP write")
	}
}

func TestRejectLinkedVault(t *testing.T) {
	p := filepath.Join(t.TempDir(), "vault")
	if err := os.Symlink(p+".missing", p); err != nil {
		t.Skip(err)
	}
	if _, err := New(p); err == nil {
		t.Fatal("linked vault accepted")
	}
}
