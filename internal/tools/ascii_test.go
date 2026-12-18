package tools

import (
	"strings"
	"testing"
)

func TestBanners(t *testing.T) {
	var s string
	for c := ' '; c <= '~'; c++ {
		s += string(c)
	}
	for _, style := range []string{"boxed", "double", "compact", "block"} {
		m, e := ASCII(Request{Input: s, Style: style})
		if e != nil || !strings.Contains(m["output"].(string), "#") {
			t.Fatal(style, e)
		}
	}
	for _, format := range strings.Fields("json go url html regex shell base64url") {
		q := Request{Input: "a'\\\n&+/.*😀", Format: format, Mode: "escape"}
		m, e := ASCII(q)
		if e != nil {
			t.Fatal(e)
		}
		u, e := ASCII(Request{Input: m["output"].(string), Format: format, Mode: "unescape"})
		if e != nil || u["output"] != q.Input {
			t.Fatal(format, u, e)
		}
	}
}
