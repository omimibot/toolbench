package tools

import (
	"strings"
	"testing"
)

func TestGitignore(t *testing.T) {
	presets := []string{"go", "go", "node"}
	for k := range ignoreGroups {
		presets = append(presets, k)
	}
	d, e := Gitignore(GitignoreRequest{presets})
	if e != nil {
		t.Fatal(e)
	}
	out := d["output"].(string)
	for _, rule := range []string{"\nbuild/\n", "\ntarget/\n", "# go\n", "node_modules/"} {
		if strings.Count(out, rule) != 1 {
			t.Fatal(out)
		}
	}
	if _, e = Gitignore(GitignoreRequest{[]string{"unknown"}}); e == nil {
		t.Fatal("unknown preset")
	}
}
func TestNginx(t *testing.T) {
	q := NginxRequest{Mode: "proxy", Domain: "example.com", Upstream: "[::1]:3000", TLS: true, Gzip: true, Websocket: true, SecurityHeaders: true}
	d, e := Nginx(q)
	if e != nil {
		t.Fatal(e)
	}
	for _, part := range []string{"proxy_pass http://[::1]:3000;", "Upgrade", "gzip on", "ssl_certificate", "nosniff"} {
		if !strings.Contains(d["output"].(string), part) {
			t.Fatal(d)
		}
	}
	for _, bad := range []string{"a;", "a\n", "a{", "a}", "a\t", "a\x00", "$host", "-a"} {
		q.Domain = bad
		if _, e = Nginx(q); e == nil {
			t.Fatal(bad)
		}
		q.Domain = "example.com"
		q.Upstream = bad + ":80"
		if _, e = Nginx(q); e == nil {
			t.Fatal(bad)
		}
	}
	for _, q.Upstream = range []string{"host:0", "host:65536", "host:80;", "host", "[bad]:80"} {
		if _, e = Nginx(q); e == nil {
			t.Fatal(q)
		}
	}
	q.Upstream = ""
	for mode, want := range map[string]string{"spa": "/index.html;", "static": "=404;"} {
		q.Mode = mode
		d, e = Nginx(q)
		if e != nil || !strings.Contains(d["output"].(string), want) {
			t.Fatal(d, e)
		}
	}
}
