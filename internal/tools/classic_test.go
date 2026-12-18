package tools

import (
	"strings"
	"testing"
)

func TestClassic(t *testing.T) {
	for _, v := range [][3]string{
		{"base58", "Hello World", "JxF12TrwUP45BMd"}, {"base58", "\x00\x00a", "112g"}, {"base85", "Hello", "87cURDZ"}, {"morse", "SOS 1", "... --- ... / .----"}, {"nato", "ABC", "Alfa Bravo Charlie"}, {"braille", "Abc 12a", "⠠⠁⠃⠉ ⠼⠁⠃⠰⠁"}, {"vigenere", "Attack at dawn!", "Lxfopv ef rnhr!"}, {"gzip", "abc", ""}} {
		q := ClassicRequest{Algorithm: v[0], Input: v[1], Key: "LEMON", Format: "hex"}
		m, e := Classic(q)
		if e != nil || v[2] != "" && m["output"] != v[2] {
			t.Fatal(v, m, e)
		}
		q.Input = m["output"].(string)
		q.Mode = "decode"
		if m, e = Classic(q); e != nil || m["output"] != v[1] {
			t.Fatal(v, m, e)
		}
	}
	m, e := Chain(Request{Input: "SOS", Steps: strings.Fields("morse_e gzip_e b85e b58e b58d b85d gzip_d morse_d")})
	if e != nil || m["output"] != "SOS" {
		t.Fatal(m, e)
	}
	for _, algo := range []string{"base58", "base85", "gzip", "morse", "vigenere"} {
		if _, e := Classic(ClassicRequest{Input: "~", Algorithm: algo, Mode: "decode"}); e == nil {
			t.Fatal(algo)
		}
	}
	zip, e := classicTransform(ClassicRequest{Algorithm: "gzip", Input: strings.Repeat("x", 4<<20+1)})
	if e != nil {
		t.Fatal(e)
	}
	if _, e := transform(zip, "gzip_d"); e == nil {
		t.Fatal("decompression limit")
	}
}
