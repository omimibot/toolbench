package server

import (
	"strings"
	"testing"
)

func TestLinksRoutes(t *testing.T) {
	t.Setenv("PATH", t.TempDir())
	h := New(host)
	token := session(t, h)
	for path, body := range map[string]string{"parse": `{"input":"av170001","qr":"original"}`, "inspect": `{"url":"http://127.0.0.1"}`, "media/probe": `{"url":"http://[::1]"}`, "media/download": `{"url":"https://8.8.8.8","preset":"direct","flags":"--exec"}`, "media/status": "", "media/cancel": `{"id":"unknown"}`} {
		method := "POST"
		want := 400
		if path == "media/status" {
			method = "GET"
			want = 200
		}
		if path == "parse" {
			want = 200
		}
		call := func(key string) int {
			w := request(h, method, "/api/links/"+path, host, "", key, body)
			if w.Code == 200 && path == "parse" && !strings.Contains(w.Body.String(), "BV17x411w7KC") {
				t.Fatal(w.Body)
			}
			return w.Code
		}
		if call("") != 403 || call(token) != want {
			t.Error(path)
		}
	}
}
