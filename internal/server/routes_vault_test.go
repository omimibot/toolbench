package server

import (
	"encoding/json"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestVaultRoutes(t *testing.T) {
	h := New(host)
	token := session(t, h)
	var key string
	call := func(path, body string, status int) map[string]any {
		t.Helper()
		method := "POST"
		if body == "" {
			method = "GET"
		}
		r := httptest.NewRequest(method, "http://"+host+"/api/vault/"+path, strings.NewReader(body))
		r.Header.Set("X-Toolbench-Token", token)
		r.Header.Set("X-Vault-Session", key)
		w := httptest.NewRecorder()
		h.ServeHTTP(w, r)
		var result map[string]any
		if w.Code != status || json.Unmarshal(w.Body.Bytes(), &result) != nil || strings.Contains(w.Body.String(), "MZXW6") || strings.Contains(w.Body.String(), "\"secret\"") {
			t.Fatal(path, w.Code)
		}
		return result
	}
	if call("status", "", 200)["state"] != "uninitialized" {
		t.Fatal()
	}
	call("status?password=x", "", 400)
	call("init", `{"password":"test"}`, 200)
	s := call("unlock", `{"password":"test"}`, 200)["session"].(string)
	call("codes", "", 401)
	call("notes", "", 401)
	for _, p := range []string{"notes", "notes/delete", "lock", "password", "accounts", "accounts/delete", "hotp/next", "import/preview", "import/commit", "qr", "backup/export", "backup/import"} {
		call(p, "{}", 401)
	}
	key = s
	note := call("notes", `{"title":"example","body":"body","tags":["tag"]}`, 200)["note"].(map[string]any)
	if len(call("notes", "", 200)["notes"].([]any)) != 1 {
		t.Fatal("missing note")
	}
	call("notes/delete", `{"id":"`+note["id"].(string)+`"}`, 200)
	uri := `{"uri":"otpauth://totp/Steam:test?secret=MZXW6"}`
	if !call("import/preview", uri, 200)["accounts"].([]any)[0].(map[string]any)["suggestSteam"].(bool) {
		t.Fatal()
	}
	if len(call("codes", "", 200)["accounts"].([]any)) != 0 {
		t.Fatal()
	}
	call("import/commit", strings.TrimSuffix(uri, "}")+`,"steam":[0]}`, 200)
	call("accounts", `{"kind":"hotp","name":"example","secret":"MZXW6"}`, 200)
	list := call("codes", "", 200)["accounts"].([]any)
	if len(list[0].(map[string]any)["code"].(string)) != 5 || list[1].(map[string]any)["code"] != nil {
		t.Fatal()
	}
	id := `{"id":"` + list[1].(map[string]any)["id"].(string) + `"}`
	call("hotp/next", id, 200)
	if !strings.HasPrefix(call("qr", id, 200)["image"].(string), "data:image/png;base64,") {
		t.Fatal()
	}
	call("accounts/delete", id, 200)
	call("backup/export", "{}", 200)
	call("lock", "{}", 200)
	call("codes", "", 401)
}
