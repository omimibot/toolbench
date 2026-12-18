package tools

import (
	"go/parser"
	"go/token"
	"strings"
	"testing"
)

func TestCurlSnippets(t *testing.T) {
	r, e := Curl(Source{"curl -L -k -XPUT -H 'X-Test: one two' -A agent -u u:p -b x=y --data-raw '@raw' --data-binary ab --data-urlencode 'q=a b' https://example.org"})
	if e != nil {
		t.Fatal(e)
	}
	if _, e = parser.ParseFile(token.NewFileSet(), "example.go", r["go"].(string), 0); e != nil {
		t.Fatal(e)
	}
	for _, k := range []string{"go", "python", "javascript", "powershell"} {
		s := r[k].(string)
		for _, want := range []string{"PUT", "one two", "Basic dTpw", "q=a%20b", "@raw", "x=y", "agent"} {
			if !strings.Contains(s, want) {
				t.Fatal(k, s)
			}
		}
	}
	for _, s := range []string{"curl -d @secret https://x", "curl 'https://x", "curl file:///foo", "curl -X"} {
		if _, e := Curl(Source{s}); e == nil {
			t.Fatal(s)
		}
	}
}
