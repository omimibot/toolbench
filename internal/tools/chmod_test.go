package tools

import (
	"fmt"
	"testing"
)

func TestModeRoundtrip(t *testing.T) {
	for i := 0; i <= 07777; i++ {
		s := fmt.Sprintf("%03o", i)
		d, e := Chmod(ModeInput{Input: s})
		if e != nil {
			t.Fatal(e)
		}
		for _, q := range []ModeInput{{Input: "-" + d["symbolic"].(string)}, {Bits: d["bits"].(map[string]bool)}} {
			r, e := Chmod(q)
			if e != nil || r["octal"] != s {
				t.Fatal(s, r, e)
			}
		}
	}
	r, e := Chmod(ModeInput{Input: "0777", Umask: "022"})
	if e != nil || r["effective"] != "755" {
		t.Fatal(r, e)
	}
	for _, s := range []string{"7777x", "rwx------x", "778"} {
		if _, e := Chmod(ModeInput{Input: s}); e == nil {
			t.Fatal(s)
		}
	}
}
