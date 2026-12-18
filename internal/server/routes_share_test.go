package server

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestShareControl(t *testing.T) {
	h := New(host)
	token := session(t, h)
	for _, action := range []string{"status", "stage", "start", "rotate-pin", "stop"} {
		method := "POST"
		if action == "status" {
			method = "GET"
		}
		for _, args := range [][3]string{{host, "", ""}, {host, "http://evil.test", token}, {"localhost", "", token}} {
			if request(h, method, "/api/share/"+action, args[0], args[1], args[2], "{}").Code != 403 {
				t.Fatal(action)
			}
		}
	}
	call := func(action string) string {
		t.Helper()
		method := "POST"
		if action == "status" {
			method = "GET"
		}
		w := request(h, method, "/api/share/"+action, host, "http://"+host, token, "{}")
		if w.Code != 200 {
			t.Fatal(w.Body.String())
		}
		return w.Body.String()
	}
	call("start")
	defer call("stop")
	var st struct {
		PIN, QR                 string
		Active, Allow, Discover bool
	}
	if json.Unmarshal([]byte(call("status")), &st) != nil || len(st.PIN) != 6 || !strings.HasPrefix(st.QR, "data:image/png;base64,iVBOR") || !st.Active || st.Allow || st.Discover {
		t.Fatal("bad defaults")
	}
	old := st.PIN
	call("rotate-pin")
	if json.Unmarshal([]byte(call("status")), &st) != nil || st.PIN == old {
		t.Fatal("pin unchanged")
	}
}
