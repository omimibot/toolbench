package tools

import (
	"strings"
	"testing"
)

func TestReactMarkup(t *testing.T) {
	r, e := JSX(Source{`<label for=a class='test' tabindex="2" aria-label=">" style="font-size: 2em; background-image: url('data:a;b'); --x: red"><input readonly><br><hr><img src="/a"><svg viewbox="0 0 2 2"><path stroke-width="2" fill-rule="evenodd"/></svg>{x}</label>`})
	if e != nil {
		t.Fatal(e)
	}
	for _, want := range []string{`htmlFor="a"`, `className="test"`, `tabIndex="2"`, `aria-label=">"`, `style={{ fontSize: "2em", backgroundImage: "url('data:a;b')", "--x": "red" }}`, `<input readOnly />`, `<br /><hr /><img src="/a" />`, `viewBox=`, `strokeWidth=`, `fillRule=`, `&#123;x&#125;`} {
		if !strings.Contains(r["output"].(string), want) {
			t.Fatal(want, r)
		}
	}
	for _, s := range []string{"<!--", "<div", `<a href="`} {
		if _, err := JSX(Source{s}); err == nil {
			t.Fatal(s)
		}
	}
}
func TestCSSFormats(t *testing.T) {
	s := `@media screen { a:hover, .foo :focus { content: "a ; } b"; /* keep */ color: red; width: calc(100% - 2px); } }`
	r, e := CSS(CSSRequest{s, "minify"})
	want := `@media screen{a:hover,.foo :focus{content:"a ; } b";/* keep */ color:red;width:calc(100% - 2px);}}`
	if e != nil || r["output"] != want || r["original_bytes"] != len(s) || r["output_bytes"] != len(want) || r["savings_percent"].(float64) <= 0 {
		t.Fatal(r, e)
	}
	r, e = CSS(CSSRequest{want, "beautify"})
	if e != nil || !strings.Contains(r["output"].(string), "a:hover, .foo :focus {\n    content: ") {
		t.Fatal(r, e)
	}
	for _, s := range []string{"}", "a {", "/*", "'", "("} {
		if _, e := CSS(CSSRequest{s, ""}); e == nil {
			t.Fatal(s)
		}
	}
}
