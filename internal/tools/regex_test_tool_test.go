package tools

import (
	"strings"
	"testing"
)

func TestRegexPreview(t *testing.T) {
	r, e := RegexTest(RegexInput{Pattern: "^(?P<n>a)(.)", Flags: "ims", Input: "é\nA\n", Replacement: "$2$n"})
	if e != nil || r["preview"] != "é\n\nA" || r["matches"].([]M)[0]["start"] != 3 {
		t.Fatal(r, e)
	}
	r, e = RegexTest(RegexInput{Pattern: "a", Input: strings.Repeat("a", 501)})
	if e != nil || r["truncated"] != true || len(r["matches"].([]M)) != 500 || r["preview"] != "a" {
		t.Fatal(e)
	}
	for _, q := range []RegexInput{{Pattern: "("}, {Flags: "g"}, {Pattern: "(.*)", Input: strings.Repeat("a", 100000), Replacement: strings.Repeat("$1", 1000)}} {
		if _, e := RegexTest(q); e == nil {
			t.Fatal("missing error")
		}
	}
}
