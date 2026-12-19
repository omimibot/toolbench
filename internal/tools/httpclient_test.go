package tools

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestHTTPClient(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/big":
			io.WriteString(w, strings.Repeat("x", 2<<20+1))
		case "/redirect":
			http.Redirect(w, r, "http://169.254.169.254/", 302)
		default:
			body, _ := io.ReadAll(r.Body)
			if r.Header.Get("X-Test") != "ok" || r.Method != "PATCH" || string(body) != "it's" {
				t.Error("request mismatch")
			}
			w.Header().Set("Content-Type", "application/json")
			io.WriteString(w, `{"ok":true}`)
		}
	}))
	defer srv.Close()
	ctx := context.Background()
	q := HTTPRequest{Method: "PATCH", URL: srv.URL, Headers: map[string]string{"X-Test": "ok"}, Body: "it's"}
	if _, e := HTTPClient(ctx, q); e == nil {
		t.Fatal("implicit loopback")
	}
	q.AllowLoopback = true
	q.URL = strings.Replace(srv.URL, "127.0.0.1", "localhost", 1)
	d, e := HTTPClient(ctx, q)
	if e != nil || d["status"] != 200 || d["content_type"] != "application/json" || d["body"] != "{\n  \"ok\": true\n}" || !strings.Contains(d["curl"].(string), `'it'\''s'`) {
		t.Fatal(d, e)
	}
	q.URL = srv.URL + "/redirect"
	if d, e := HTTPClient(ctx, q); e != nil || d["status"] != 302 {
		t.Fatal(d, e)
	}
	q.URL = srv.URL + "/big"
	if _, e := HTTPClient(ctx, q); e == nil {
		t.Fatal("oversized")
	}
	if canIndent([]byte(strings.Repeat("[", 2000)+strings.Repeat("]", 2000)), 2<<20) {
		t.Fatal("unbounded expansion")
	}
}
func TestHTTPBoundary(t *testing.T) {
	for _, host := range []string{"169.254.169.254", "10.1.2.3", "172.16.1.1", "192.168.1.1", "100.64.0.1", "127.0.0.2", "[fc00::1]", "[fe80::1]", "[::ffff:127.0.0.1]", "localhost@127.0.0.1", "0.0.0.0"} {
		for _, allow := range []bool{false, true} {
			_, e := HTTPClient(context.Background(), HTTPRequest{Method: "GET", URL: "http://" + host, AllowLoopback: allow})
			if e == nil || !strings.Contains(e.Error(), "public HTTP") {
				t.Errorf("%s: %v", host, e)
			}
		}
	}
}
