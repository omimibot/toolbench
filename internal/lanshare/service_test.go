package lanshare

import (
	"archive/zip"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

type fixture struct {
	*testing.T
	m           *Manager
	s           *session
	base, token string
}

func setup(t *testing.T, c Config) *fixture {
	t.Helper()
	m := New(context.Background())
	t.Cleanup(m.Close)
	if e := m.Start(c); e != nil {
		t.Fatal(e)
	}
	return &fixture{t, m, m.current, m.Status().URLs[0], ""}
}

func (f *fixture) req(method, path, body string) *http.Request {
	r := httptest.NewRequest(method, f.base+path, strings.NewReader(body))
	r.Header.Set("Origin", f.base)
	r.Header.Set("X-Share-Token", f.token)
	return r
}

func (f *fixture) do(r *http.Request, want int) *httptest.ResponseRecorder {
	f.Helper()
	w := httptest.NewRecorder()
	f.s.server.Handler.ServeHTTP(w, r)
	if w.Code != want {
		f.Fatalf("%s %s got %d want %d", r.Method, r.URL, w.Code, want)
	}
	return w
}

func (f *fixture) pair() *http.Request {
	return f.req("POST", "/pair", fmt.Sprintf(`{"pin":%q}`, f.m.Status().PIN))
}

func (f *fixture) login() *http.Cookie {
	w := f.do(f.pair(), 200)
	var result map[string]string
	if json.Unmarshal(w.Body.Bytes(), &result) != nil || len(result["token"]) != 64 {
		f.Fatal("missing token")
	}
	f.token = result["token"]
	return w.Result().Cookies()[0]
}

func TestIsolation(t *testing.T) {
	f := setup(t, Config{})
	for _, p := range []string{"/api/vault/status", "/api/share/status", "/api/system", "/js/app.js", "/files/../pair"} {
		f.do(f.req("GET", p, ""), 404)
	}
	w := f.do(f.req("GET", "/", ""), 200)
	if strings.Contains(w.Body.String(), "toolbench-token") || !strings.Contains(w.Header().Get("Content-Security-Policy"), "default-src 'none'") || w.Header().Get("Access-Control-Allow-Origin") != "" {
		t.Fatal("unsafe LAN page")
	}
	for _, origin := range []string{"null", "https://evil.test", f.base + ".evil", ""} {
		r := f.pair()
		r.Header.Set("Origin", origin)
		f.do(r, 403)
	}
	r := f.pair()
	r.Header.Del("Origin")
	f.do(r, 403)
	r = f.pair()
	r.Header.Add("Origin", f.base)
	f.do(r, 403)
	r = f.pair()
	r.Host = "localhost"
	f.do(r, 403)
	f.do(f.req("GET", "/files", ""), 401)
	cookie := f.login()
	if cookie.SameSite != http.SameSiteStrictMode || !cookie.HttpOnly || cookie.Path != "/files/" {
		t.Fatal(cookie)
	}
	f.do(f.req("POST", "/upload", ""), 403)
	f.do(f.req("GET", "/files", ""), 200)
	f.m.Stop()
	f.do(f.req("GET", "/files", ""), 410)
	if len(f.s.tokens) != 0 || f.s.secret != "" {
		t.Fatal("not revoked")
	}
}

func TestPairing(t *testing.T) {
	f := setup(t, Config{})
	old := f.m.Status().PIN
	for ip := 1; ip <= 4; ip++ {
		for n := 0; n <= 5; n++ {
			r := f.req("POST", "/pair", `{"pin":"bad"}`)
			r.RemoteAddr = fmt.Sprintf("10.0.0.%d:3333", ip)
			r.Header.Set("X-Forwarded-For", fmt.Sprint(n))
			code := 401
			if n == 5 {
				code = 429
			}
			f.do(r, code)
		}
	}
	f.do(f.pair(), 429)
	if !f.m.Status().Locked {
		t.Fatal("expected global lock")
	}
	if f.m.Rotate() != nil || old == f.m.Status().PIN {
		t.Fatal("rotation failed")
	}
	f.login()
	f.s.state.PINExpires = time.Now().Add(-time.Minute)
	f.do(f.pair(), 410)
	f.do(f.req("GET", "/files", ""), 200)
	f.s.state.Expires = time.Now().Add(-time.Second)
	f.do(f.req("GET", "/files", ""), 410)
}

func TestFiles(t *testing.T) {
	dir := t.TempDir()
	p := filepath.Join(dir, "a.txt")
	if e := os.WriteFile(p, []byte("abcdef"), 0600); e != nil {
		t.Fatal(e)
	}
	f := setup(t, Config{Paths: []string{dir, p}})
	cookie := f.login()
	files := f.m.Status().Files
	if strings.Contains(f.do(f.req("GET", "/files", ""), 200).Body.String(), dir) {
		t.Fatal("path leak")
	}
	f.do(f.req("GET", "/files/a.txt", ""), 404)
	r := f.req("GET", "/files/"+files[1].ID, "")
	r.Header.Del("X-Share-Token")
	r.AddCookie(cookie)
	r.Header.Set("Range", "bytes=1-3")
	w := f.do(r, 206)
	if w.Body.String() != "bcd" || !strings.HasPrefix(w.Header().Get("Content-Disposition"), "attachment") || w.Header().Get("X-Content-Type-Options") != "nosniff" {
		t.Fatal(w)
	}
	if e := os.WriteFile(filepath.Join(dir, "later"), nil, 0600); e != nil {
		t.Fatal(e)
	}
	w = f.do(f.req("GET", "/files/"+files[0].ID, ""), 200)
	z, e := zip.NewReader(bytes.NewReader(w.Body.Bytes()), int64(w.Body.Len()))
	if e != nil || len(z.File) != 1 || z.File[0].Name != "a.txt" {
		t.Fatal(e)
	}
	src, e := z.File[0].Open()
	if e != nil {
		t.Fatal(e)
	}
	defer src.Close()
	if b, e := io.ReadAll(src); e != nil || string(b) != "abcdef" {
		t.Fatal(e)
	}
	if e := os.Rename(p, p+".old"); e != nil {
		t.Fatal(e)
	}
	if e := os.Symlink(p+".old", p); e != nil {
		t.Skip(e)
	}
	for _, name := range []string{dir, p, p + "/../a.txt"} {
		if _, e := snapshot(name); e == nil {
			t.Fatal(name)
		}
	}
	f.do(r, 410)
}

func TestInbox(t *testing.T) {
	f := setup(t, Config{Allow: true, Receive: t.TempDir(), Limit: 1})
	f.login()
	upload := func(name, body string) *http.Request {
		r := f.req("POST", "/upload", body)
		r.Header.Set("X-File-Name", url.QueryEscape(name))
		return r
	}
	for _, name := range []string{"", ".", "..", "../file", "a/b", "/abs", `a\b`, `\\unc\x`, "C:foo", "a:ads", "con", "PRN.txt", "AUX", "nul", "CoM1.foo", "LPT9", "trailing.", "space ", "x\x00y"} {
		f.do(upload(name, "x"), 400)
	}
	f.do(upload("big", strings.Repeat("x", 1<<20+1)), 413)
	r := upload("broken", "")
	r.Body = io.NopCloser(io.MultiReader(strings.NewReader("partial"), errReader{}))
	f.do(r, 400)
	dir := f.m.Status().Inbox
	if entries, e := os.ReadDir(dir); e != nil || len(entries) > 0 {
		t.Fatal("partial file retained", e)
	}
	for _, data := range []string{"abc", "def"} {
		f.do(upload("photo.png", data), 201)
	}
	st := f.m.Status()
	if len(st.Received) != 2 || st.Received[0].ID == st.Received[1].ID || len(st.Log) != 4 {
		t.Fatal(st)
	}
	for i, file := range st.Received {
		b, e := os.ReadFile(filepath.Join(dir, file.ID))
		if e != nil || string(b) != []string{"abc", "def"}[i] || file.Name != "photo.png" {
			t.Fatal(file, e)
		}
	}
}

type errReader struct{}

func (errReader) Read([]byte) (int, error) { return 0, io.ErrUnexpectedEOF }

func TestStageAndLimits(t *testing.T) {
	m := New(context.Background())
	defer m.Close()
	for _, c := range []Config{{TTL: 4}, {TTL: 121}, {Limit: -1}, {Interface: "localhost"}, {Allow: true}} {
		if m.Start(c) == nil {
			t.Fatal(c)
		}
	}
	if e := m.Stage("one", strings.NewReader("1")); e != nil {
		t.Fatal(e)
	}
	if e := m.Start(Config{Allow: true, Receive: t.TempDir()}); e != nil {
		t.Fatal(e)
	}
	if e := m.Stage("two", strings.NewReader("2")); e != nil {
		t.Fatal(e)
	}
	st := m.Status()
	if len(st.Files) != 2 || !strings.HasPrefix(st.URLs[0], "http://127.0.0.1:") {
		t.Fatal(st)
	}
	f := fixture{t, m, m.current, st.URLs[0], ""}
	f.login()
	for i := 0; i < 4; i++ {
		f.s.downloads <- struct{}{}
	}
	for i := 0; i < 2; i++ {
		f.s.uploads <- struct{}{}
	}
	f.do(f.req("GET", "/files/"+st.Files[0].ID, ""), 429)
	f.do(f.req("POST", "/upload", ""), 429)
	temp := m.temp
	m.Stop()
	if _, e := os.Stat(temp); !os.IsNotExist(e) {
		t.Fatal("stage not cleaned")
	}
}

func TestCancellation(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	m := New(ctx)
	defer m.Close()
	if e := m.Start(Config{}); e != nil {
		t.Fatal(e)
	}
	addr := strings.TrimPrefix(m.Status().URLs[0], "http://")
	cancel()
	until := time.Now().Add(time.Second)
	for m.Status().Active && time.Now().Before(until) {
		time.Sleep(time.Millisecond)
	}
	if c, e := net.DialTimeout("tcp4", addr, time.Second); e == nil {
		c.Close()
		t.Fatal("port still open")
	}
}

func TestDiscovery(t *testing.T) {
	f := setup(t, Config{})
	_, subnet, _ := net.ParseCIDR("192.168.1.0/24")
	networks := []network{{subnet: subnet}}
	peer := Peer{Name: "test", URL: "http://192.168.1.2:8080", ID: random(16)}
	data, err := json.Marshal(peer)
	if err != nil {
		t.Fatal(err)
	}
	var fields map[string]any
	if json.Unmarshal(data, &fields) != nil || len(fields) != 3 || fields["ID"] != peer.ID || fields["URL"] != peer.URL || fields["Name"] != peer.Name {
		t.Fatal("unexpected beacon contents")
	}
	for _, addr := range []string{"192.168.1.3", "10.0.0.2"} {
		f.s.acceptBeacon(networks, net.ParseIP(addr), data)
	}
	if len(f.m.Status().Peers) != 0 {
		t.Fatal("accepted wrong source")
	}
	f.s.acceptBeacon(networks, net.ParseIP("192.168.1.2"), data)
	if len(f.m.Status().Peers) != 1 {
		t.Fatal("missing peer")
	}
	peer.seen = time.Now().Add(-time.Minute)
	f.s.peers[peer.ID] = peer
	if len(f.m.Status().Peers) != 0 {
		t.Fatal("stale peer")
	}
}

func TestArchiveChangedFile(t *testing.T) {
	dir := t.TempDir()
	p := filepath.Join(dir, "a")
	if e := os.WriteFile(p, []byte("before"), 0600); e != nil {
		t.Fatal(e)
	}
	f, e := snapshot(dir)
	if e != nil {
		t.Fatal(e)
	}
	if e = os.WriteFile(p, []byte("after"), 0600); e != nil {
		t.Fatal(e)
	}
	if f.archive(io.Discard) == nil {
		t.Fatal("changed entry accepted")
	}
}
