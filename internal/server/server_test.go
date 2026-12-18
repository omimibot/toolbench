package server

import (
	"archive/zip"
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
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
	for path, parts := range map[string][]string{"/": {"toolbench-token", "/styles/md3.css", "/js/app.js", "dialog"}, "/styles/md3.css": {"--surface-container-lowest", "--primary-container", "--error-container", "--outline-variant", ".switch", ".tonal", "56px", "32px"}, "/js/app.js": {"X-Toolbench-Token", "localStorage", "Google Blue", "Forest Green", "Memory & Auto-Clean", "CTF", "Network", "Security", "Dev Studio"}} {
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
		w := request(h, "GET", "/api/"+k, host, "", "", "")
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
