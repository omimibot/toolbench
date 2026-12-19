package server

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func TestPowerRoutes(t *testing.T) {
	config := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", config)
	t.Setenv("AppData", config)
	t.Setenv("HOME", config)
	h := New(host)
	key := session(t, h)
	for _, route := range []string{"system/search", "system/manifest", "system/ip-convert", "dev/nginx", "dev/gitignore", "dev/template", "analyze/ua", "analyze/protobuf", "system/mac", "dev/json-types", "dev/timezones", "security/key-inspect", "analyze/hex", "convert/xml", "dev/env-diff", "dev/docker-compose", "security/certgen", "ctf/classic", "convert/qr", "dev/json-query", "dev/json-diff", "dev/calc", "security/http-headers", "security/keygen", "security/hmac", "links/media/transcode", "security/x509", "security/regex-test", "system/chmod", "dev/curl", "dev/sql", "dev/markdown", "dev/text", "vault/notes", "vault/notes/delete", "convert/data", "dev/cron", "dev/cidr", "dev/color", "dev/secrets", "disk/rename/preview", "disk/rename/apply", "disk/rename/undo", "disk/rename/history"} {
		method := "POST"
		if route == "disk/rename/history" {
			method = "GET"
		}
		for _, v := range [][3]string{{host, "", ""}, {host, "http://evil.test", key}, {"evil.test", "", key}} {
			if got := request(h, method, "/api/"+route, v[0], v[1], v[2], "{}").Code; got != 403 {
				t.Fatalf("%s: got %d", route, got)
			}
		}
	}
	call := func(path string, q any, want int) map[string]any {
		t.Helper()
		method := "POST"
		if q == nil {
			method = "GET"
		}
		raw, e := json.Marshal(q)
		if e != nil {
			t.Fatal(e)
		}
		w := request(h, method, "/api/"+path, host, "http://"+host, key, string(raw))
		var result map[string]any
		if w.Code != want || json.Unmarshal(w.Body.Bytes(), &result) != nil {
			t.Fatalf("%s: %d %s", path, w.Code, w.Body.String())
		}
		return result
	}
	for path, q := range map[string]map[string]string{
		"analyze/protobuf":   {"input": "0801"},
		"dev/json-types":     {"input": "[]", "language": "all"},
		"system/mac":         {"mode": "generate"},
		"dev/timezones":      {"input": "now"},
		"analyze/hex":        {"input": "abc"},
		"convert/xml":        {"input": "<x/>"},
		"dev/env-diff":       {"input": "A=1"},
		"dev/docker-compose": {"input": "docker run app"},
		"security/certgen":   {"common_name": "localhost"},
		"ctf/classic":        {"input": "ABC", "algorithm": "morse"},
		"convert/data":       {"input": "A=1", "from": "env", "to": "json"},
		"dev/cron":           {"input": "@daily"},
		"dev/cidr":           {"input": "::1/128"},
		"dev/color":          {"input": "#abc"},
		"dev/secrets":        {"mode": "uuidv7"},
	} {
		call(path, q, 200)
	}
	cert := call("security/certgen", map[string]string{"common_name": "localhost"}, 200)
	inspected := call("security/key-inspect", map[string]any{"input": cert["private_key"], "other": cert["output"]}, 200)
	if inspected["match"] != true {
		t.Fatal("expected a matching certificate")
	}
	dir := t.TempDir()
	if e := os.WriteFile(filepath.Join(dir, "old"), nil, 0600); e != nil {
		t.Fatal(e)
	}
	const prefix = "disk/rename/"
	empty := map[string]string{}
	call(prefix+"apply", empty, 400)
	d := call(prefix+"preview", map[string]string{"path": dir, "find": "old", "replace": "new"}, 200)
	token := map[string]any{"preview": d["preview"]}
	call(prefix+"apply", token, 200)
	call(prefix+"apply", token, 400)
	if call(prefix+"history", nil, 200)["available"] != true {
		t.Fatal("missing history")
	}
	call(prefix+"undo", empty, 200)
	if _, e := os.Stat(filepath.Join(dir, "old")); e != nil {
		t.Fatal(e)
	}
	if call(prefix+"history", nil, 200)["available"] != false {
		t.Fatal("undo did not clear history")
	}
}
