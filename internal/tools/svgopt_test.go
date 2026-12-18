package tools

import (
	"strings"
	"testing"
)

func TestSVG(t *testing.T) {
	p := 2
	m, e := SVG(Request{Input: `<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="editor" onload="x">
 <!--note--><metadata>test</metadata><inkscape:grid/><g><defs/></g><foreignObject/><script>x</script>
 <text> a b </text><rect inkscape:x="foo" width="2.347" href="Java&#x9;Script:x"/></svg>`, Precision: &p})
	if e != nil || len(m["findings"].([]string)) != 4 || m["saved_percent"].(float64) <= 0 || m["output"] != `<svg xmlns="http://www.w3.org/2000/svg"><text> a b </text><rect width="2.35"/></svg>` {
		t.Fatal(m, e)
	}
	for _, s := range []string{"", "<svg></g>", "<svg/>x", "<svg/><svg/>", "<html/>", strings.Repeat("<svg>", 257)} {
		if _, e := SVG(Request{Input: s}); e == nil {
			t.Fatal(s)
		}
	}
}

func TestPathRounding(t *testing.T) {
	if got := roundSVG("M1.23.45L8.14-0.03", 1); got != "M1.2 0.5L8.1 0" {
		t.Fatal(got)
	}
}
