package server

import (
	"archive/zip"
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"path"
	"regexp"
	"strings"
	"testing"

	"github.com/omimibot/toolbench/internal/tools"
)

const host = "127.0.0.1:3210"

func request(h http.Handler, method, path, addr, origin, token, body string) *httptest.ResponseRecorder {
	r := httptest.NewRequest(method, "http://"+addr+path, strings.NewReader(body))
	if origin != "" {
		r.Header.Set("Origin", origin)
	}
	r.Header.Set("X-Toolbench-Token", token)
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	return w
}

func session(t *testing.T, h http.Handler) string {
	w := request(h, "GET", "/", host, "", "", "")
	match := regexp.MustCompile(`content="([a-f0-9]{64})"`).FindStringSubmatch(w.Body.String())
	if w.Code != 200 || len(match) != 2 || w.Header().Get("Cache-Control") != "no-store" || strings.Contains(w.Body.String(), "__TOKEN__") {
		t.Fatal("index or token")
	}
	return match[1]
}

func TestMiddleware(t *testing.T) {
	h := New(host)
	key := session(t, h)
	for _, v := range [][3]string{{"evil.test", "", ""}, {host, "http://example.com", key}, {host, "null", key}, {host, "http://127.0.0.1:123", key}, {host, "", ""}, {host, "", "bogus"}, {host, "", session(t, New(host))}} {
		if request(h, "POST", "/api/dev/json", v[0], v[1], v[2], "{}").Code != 403 {
			t.Fatal(v)
		}
	}
	if request(h, "GET", "/", "localhost", "", "", "").Code != 403 {
		t.Fatal("rebind")
	}
	for _, body := range []string{"null", "{", "{}{}", "{\"unknown\":true}", "{}"} {
		if request(h, "POST", "/api/dev/json", host, "", key, body).Code != 400 {
			t.Fatal(body)
		}
	}
}

func TestEmbedded(t *testing.T) {
	h := New(host)
	for path, parts := range map[string][]string{
		"/":               {"toolbench-token", "/styles/md3.css", "/js/app.js", "dialog"},
		"/styles/md3.css": {"--surface-container-lowest", "--primary-container", "--error-container", "--outline-variant", ".switch", ".tonal", "56px", "32px"},
		"/js/app.js":      {"localStorage", "Google Blue", "Forest Green", "Memory & Auto-Clean"},
		"/js/api.js":      {"X-Toolbench-Token", "signal"},
		"/js/registry.js": {"CTF", "Network", "Vault", "Studio", "Analyze", "Share", "Links"},
	} {
		w := request(h, "GET", path, host, "", "", "")
		for _, v := range parts {
			if !strings.Contains(w.Body.String(), v) {
				t.Errorf("%s missing %s", path, v)
			}
		}
	}
}

func TestRoutes(t *testing.T) {
	h := New(host)
	key := session(t, h)
	for _, k := range []string{"system", "ports", "memory/status"} {
		w := request(h, "GET", "/api/"+k, host, "", key, "")
		if w.Code != 200 || !json.Valid(w.Body.Bytes()) {
			t.Fatal(k)
		}
	}
	if w := request(h, "POST", "/api/memory/policy", host, "http://"+host, key, `{"enabled":true,"mode":"both","threshold_percent":82,"interval_minutes":20,"poll_seconds":15,"cooldown_seconds":90,"trim_processes":false,"drop_caches":false,"drop_caches_level":1,"clean_temp":false,"temp_min_age_minutes":60,"exclude_processes":["toolbench"]}`); w.Code != 200 || !strings.Contains(w.Body.String(), `"enabled":true`) {
		t.Fatal("memory policy update:", w.Code, w.Body.String())
	}
	if w := request(h, "POST", "/api/memory/policy", host, "http://"+host, key, `{"threshold_percent":10}`); w.Code != 400 {
		t.Fatal("expected 400 for invalid threshold:", w.Code)
	}
	if w := request(h, "POST", "/api/memory/policy", host, "http://"+host, key, `{"bogus":true}`); w.Code != 400 {
		t.Fatal("expected 400 for unknown field:", w.Code)
	}
	if w := request(h, "POST", "/api/memory/clean", host, "http://"+host, key, `{"dry_run":true}`); w.Code != 200 || !strings.Contains(w.Body.String(), `"dry_run":true`) {
		t.Fatal("memory clean dry_run:", w.Code, w.Body.String())
	}
	if w := request(h, "POST", "/api/memory/clean", host, "http://"+host, key, `{"drop_caches_level":9}`); w.Code != 400 {
		t.Fatal("expected 400 for invalid drop_caches_level:", w.Code)
	}
	if w := request(h, "POST", "/api/memory/clean", host, "http://"+host, "", `{}`); w.Code != 403 {
		t.Fatal("expected 403 without token:", w.Code)
	}
	var b bytes.Buffer
	z := zip.NewWriter(&b)
	if e := z.Close(); e != nil {
		t.Fatal(e)
	}
	dir := t.TempDir()
	for path, q := range map[string]tools.Request{"probe": {Target: "file:."}, "ctf/chain": {Input: "test", Steps: []string{"b64e"}}, "ctf/decode": {Input: "YWJj"}, "ctf/inspect": {Data: "YWJj"}, "disk/analyze": {Path: dir}, "disk/duplicates": {Path: dir}, "logs/analyze": {Input: "hi"}, "logs/ctf": {}, "security/archive": {Data: base64.StdEncoding.EncodeToString(b.Bytes())}, "security/ignore": {}, "security/regex": {Input: "abc"}, "dev/json": {Input: "{}"}, "dev/jwt": {Input: "e30.e30.x"}, "dev/diff": {}, "dev/time": {}, "dev/hash": {}} {
		body, _ := json.Marshal(q)
		w := request(h, "POST", "/api/"+path, host, "http://"+host, key, string(body))
		if w.Code != 200 || !json.Valid(w.Body.Bytes()) {
			t.Fatal(path, w.Body.String())
		}
	}
}

func TestServe(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	e := Serve(ctx, "127.0.0.1:0", func(url string) {
		defer cancel()
		res, e := http.Get(url)
		if e != nil {
			t.Fatal(e)
		}
		res.Body.Close()
		if res.StatusCode != 200 {
			t.Fatal(res.Status)
		}
	})
	if e != nil {
		t.Fatal(e)
	}
}

func TestAPIAuthorizationAndHeaders(t *testing.T) {
	h := New(host)
	const policy = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'self'"
	for _, method := range []string{"GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"} {
		for _, token := range []string{"", "wrong"} {
			w := request(h, method, "/api/memory/status", host, "", token, "")
			if w.Code != 403 {
				t.Errorf("%s with invalid token: %d", method, w.Code)
			}
		}
	}
	for _, url := range []string{"/", "/js/app.js", "/api/system", "/missing"} {
		w := request(h, "GET", url, host, "", "", "")
		if w.Header().Get("Referrer-Policy") != "no-referrer" || w.Header().Get("Content-Security-Policy") != policy {
			t.Errorf("security headers on %s: %v", url, w.Header())
		}
	}
}

func TestAssetRoutesAndModuleGraph(t *testing.T) {
	h := New(host)
	token := session(t, h)
	if w := request(h, "HEAD", "/", host, "", "", ""); strings.Contains(w.Body.String(), token) {
		t.Error("session token exposed in HEAD response")
	}
	for _, url := range []string{"/index.html", "/web/index.html", "/js/unknown.js", "/js/", "/js/../", "/js/%2e%2e/", "/js/%2Fapp.js", "/js//app.js", "/js/..%5Cindex.html", "/js/app.js.map"} {
		if w := request(h, "GET", url, host, "", token, ""); w.Code != 404 {
			t.Errorf("%s: got %d", url, w.Code)
		}
	}
	modules := map[string]string{}
	err := fs.WalkDir(assets, "web", func(name string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		mime := map[string]string{".js": "text/javascript", ".css": "text/css"}[path.Ext(name)]
		if mime == "" {
			return nil
		}
		url := strings.TrimPrefix(name, "web")
		w := request(h, "GET", url, host, "", "", "")
		raw, err := assets.ReadFile(name)
		if err != nil {
			return err
		}
		if w.Code != 200 || w.Header().Get("Content-Type") != mime || !bytes.Equal(raw, w.Body.Bytes()) || strings.Contains(w.Body.String(), token) {
			t.Errorf("invalid asset %s", url)
		}
		if path.Ext(name) == ".js" {
			modules[url] = w.Body.String()
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	imports := regexp.MustCompile(`(?m)^import\s+[^;]*?["']([^"']+)["']`)
	seen := map[string]bool{}
	var visit func(string)
	visit = func(url string) {
		if seen[url] {
			return
		}
		src, ok := modules[url]
		if !ok {
			t.Fatalf("missing module %s", url)
		}
		seen[url] = true
		for _, m := range imports.FindAllStringSubmatch(src, -1) {
			visit(path.Join(path.Dir(url), m[1]))
		}
	}
	visit("/js/app.js")
	for url := range modules {
		if !seen[url] {
			t.Errorf("unreachable module %s", url)
		}
	}
}

func TestRecoveryContract(t *testing.T) {
	h := middleware(host, "key", http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/panic":
			w.Header().Set("Content-Disposition", "attachment")
			panic("private detail")
		case "/api/encode":
			reply(w, 200, make(chan int))
		case "/api/partial":
			w.Write([]byte("start"))
			panic("private detail")
		default:
			reply(w, 200, true)
		}
	}))
	for _, p := range []string{"panic", "encode"} {
		w := request(h, "GET", "/api/"+p, host, "", "key", "")
		if w.Code != 500 || strings.TrimSpace(w.Body.String()) != `{"error":"internal server error"}` || w.Header().Get("Content-Disposition") != "" {
			t.Fatal(w)
		}
	}
	r := httptest.NewRequest("GET", "http://"+host+"/api/test", nil)
	r.Header["X-Toolbench-Token"] = []string{"key", "extra"}
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	if w.Code != 403 {
		t.Fatal(w.Code)
	}
	defer func() {
		if recover() != http.ErrAbortHandler {
			t.Error("partial response not aborted")
		}
	}()
	request(h, "GET", "/api/partial", host, "", "key", "")
}
func TestRequestBoundaries(t *testing.T) {
	h := New(host)
	key := session(t, h)
	w := request(h, "POST", "/api/analyze/hex", host, "", key, `{"path":"private-missing-filename"}`)
	if w.Code != 400 || strings.Contains(w.Body.String(), "private-missing") {
		t.Fatal(w.Body)
	}
	v := httptest.NewRequest("GET", "http://"+host+"/api/vault/status", nil)
	v.Header.Set("X-Toolbench-Token", key)
	v.Header.Add("X-Vault-Session", "a")
	v.Header.Add("X-Vault-Session", "b")
	w = httptest.NewRecorder()
	h.ServeHTTP(w, v)
	if w.Code != 400 {
		t.Fatal(w.Code)
	}
	r := httptest.NewRequest("POST", "http://"+host+"/api/share/stage", nil)
	r.ContentLength = 1<<30 + 1
	r.Header.Set("X-Toolbench-Token", key)
	w = httptest.NewRecorder()
	h.ServeHTTP(w, r)
	if w.Code != 413 {
		t.Fatal(w.Code)
	}
	for _, body := range []string{"null", "{}{}", "{}  ", "{\"unknown\":true}"} {
		r := httptest.NewRequest("POST", "/", strings.NewReader(body))
		if decodeStrict(httptest.NewRecorder(), r, 3, &struct{}{}) {
			t.Fatal(body)
		}
	}
}
