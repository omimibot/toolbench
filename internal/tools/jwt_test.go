package tools

import (
	"encoding/json"
	"testing"
)

func TestJWTMAC(t *testing.T) {
	for _, alg := range []string{"HS256", "HS384", "HS512"} {
		q := Request{Mode: "sign", Algorithm: alg, Secret: "key", Payload: json.RawMessage(`{"sub":"Alice"}`)}
		m, e := JWT(q)
		if e != nil {
			t.Fatal(e)
		}
		token := m["token"].(string)
		for _, secret := range []string{"key", "bad", ""} {
			u, e := JWT(Request{Input: token, Secret: secret})
			if e != nil || secret == "" && u["signature"] != "unverified" || secret != "" && (u["algorithm"] != alg || u["verified"] != (secret == "key")) {
				t.Fatal(u, e)
			}
		}
	}
	if _, e := JWT(Request{Mode: "sign", Algorithm: "none", Secret: "key", Input: "{}"}); e == nil {
		t.Fatal("accepted none")
	}
}
