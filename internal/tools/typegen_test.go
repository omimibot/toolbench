package tools

import (
	"go/parser"
	"go/token"
	"strings"
	"testing"
)

func TestJSONTypes(t *testing.T) {
	out, e := JSONTypes(TypeGenRequest{Input: `{"rows":[{"id":1,"ok":true,"a":null},{"id":2.5,"a":"x"}],"empty":[]}`, Language: "all"})
	if e != nil {
		t.Fatal(e)
	}
	for lang, parts := range map[string][]string{"go": {"type Root struct", "float64", "*bool", "*string", "[]any", "json:\"id\""}, "typescript": {"interface Root", "ok?: boolean", "a?: string | null"}, "rust": {"Serialize, Deserialize", "Option<bool>", "Vec<RowsItem>"}, "python": {"@dataclass", "Optional[str]", "list[RowsItem]"}} {
		for _, p := range parts {
			if !strings.Contains(out[lang].(string), p) {
				t.Errorf("%s missing %s", out[lang], p)
			}
		}
	}
	out, e = JSONTypes(TypeGenRequest{Input: `[{"a-b":1,"a b":2,"1":{},"type":false}]`, Root: "user_list", Language: "go"})
	if e != nil || len(out) != 1 {
		t.Fatal(out, e)
	}
	if _, e = parser.ParseFile(token.NewFileSet(), "types.go", "package sample\n"+out["go"].(string), 0); e != nil {
		t.Fatal(e)
	}
	for _, q := range []TypeGenRequest{{Input: "{} {}"}, {Input: "{}", Language: "unknown"}} {
		if _, e := JSONTypes(q); e == nil {
			t.Fatal(q)
		}
	}
}
