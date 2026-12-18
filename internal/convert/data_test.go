package convert

import (
	"strings"
	"testing"
)

func TestDataFormats(t *testing.T) {
	for _, tc := range []struct{ from, to, input, expected string }{
		{"json", "csv", `[{"z":"a,b","a":42}]`, "a,z\n42,\"a,b\"\n"},
		{"csv", "markdown", "b,a\nx|y,z", "| a | b |\n| --- | --- |\n| z | x\\|y |\n"},
		{"markdown", "csv", "| a | b |\n| :--- | ---: |\n| z | x\\|y |", "a,b\nz,x|y\n"},
		{"yaml", "toml", "site:\n  host: localhost\n  ports:\n    - 80\n    - 443", "[site]\nhost = \"localhost\"\nports = [80,443]\n"},
		{"toml", "yaml", "[a.b]\nx = true", "a:\n  b:\n    x: true\n"},
		{"yaml", "csv", "- name: one\n  i: 1\n- name: two\n  i: 2", "i,name\n1,one\n2,two\n"},
		{"env", "env", "# Example\nB='x=y'\nA=123", "A=\"123\"\nB=\"x=y\"\n"},
	} {
		s, e := Data(tc.from, tc.to, tc.input)
		if e != nil || s != tc.expected {
			t.Errorf("%s to %s: %q %v", tc.from, tc.to, s, e)
		}
	}
	for _, f := range []string{"yaml", "toml", "json"} {
		s := `{"a":[1,2,true,"x"],"b":{"nested":9007199254740993}}`
		a, e := Data("json", f, s)
		if e != nil {
			t.Fatal(e)
		}
		b, e := Data(f, "json", a)
		want, _ := Data("json", "json", s)
		if e != nil || b != want {
			t.Error(f, b, e)
		}
	}
}
func TestRejectedData(t *testing.T) {
	for _, tc := range []struct{ from, to, s string }{
		{"yaml", "json", "a: &ref hello"}, {"yaml", "json", "a: |\n  value"}, {"yaml", "json", "a: 1\na: 2"}, {"yaml", "json", "a: 1\n b: 2"}, {"toml", "json", "[[tables]]"}, {"toml", "json", "date = 2000-01-01"}, {"env", "json", "bad key=value"}, {"json", "env", `{"nested":{}}`}, {"json", "toml", `{"n":null}`}, {"json", "csv", "[1,2]"}, {"json", "markdown", `[{"a":1},{"b":2}]`}, {"csv", "json", "x,x\n1,2"}, {"markdown", "json", "a|b\n1|2"}, {"json", "csv", "{}{}"}, {"json", "json", strings.Repeat(" ", 1<<20+1)},
	} {
		if _, e := Data(tc.from, tc.to, tc.s); e == nil {
			t.Errorf("accepted %.40s", tc.s)
		}
	}
}
