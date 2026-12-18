package tools

import (
	"fmt"
	"reflect"
	"strings"
	"testing"
)

func TestXML(t *testing.T) {
	s := `<root xmlns:a="urn:x"><a:x id="1"/><p>Hi <b>you</b>!</p></root>`
	m, e := XML(XMLRequest{s, "format"})
	if e != nil || m["elements"] != 4 || m["attributes"] != 2 || m["output"] != "<root xmlns:a=\"urn:x\">\n  <a:x id=\"1\"/>\n  <p>Hi <b>you</b>!</p>\n</root>" {
		t.Fatal(m, e)
	}
	m, e = XML(XMLRequest{m["output"].(string), "minify"})
	if e != nil || m["output"] != s {
		t.Fatal(m, e)
	}
	for _, bad := range []string{"<a/> <b/>", "", `<a x="1" x="2"/>`, "<a>\n<b></a>", "<a>", "junk<a/>"} {
		m, e := XML(XMLRequest{bad, "validate"})
		if e != nil || m["valid"] != false || m["line"] == nil || m["column"] == nil {
			t.Fatal(m, e)
		}
	}
}
func TestEnvDiff(t *testing.T) {
	m, e := EnvDiff(EnvRequest{"export TOKEN=hidden\nX=1\nX=2\nA='keep # this'", "A=\"keep # this\" # note\nTOKEN=secret value\nB=foo"})
	if e != nil || len(m["warnings"].([]string)) != 2 || !reflect.DeepEqual(m["missing"], []string{"X"}) || !reflect.DeepEqual(m["added"], []string{"B"}) || !reflect.DeepEqual(m["changed"], []string{"TOKEN"}) || strings.Contains(fmt.Sprint(m), "secret") || strings.Contains(fmt.Sprint(m), "hidden") {
		t.Fatal(m, e)
	}
}

func TestXMLPositionsAndWhitespace(t *testing.T) {
	m, e := XML(XMLRequest{"<a>\n<b></a>", "validate"})
	if e != nil || m["line"] != 2 || m["column"] != 8 {
		t.Fatal(m, e)
	}
	for _, s := range []string{"<a>  </a>", "<a></a>", `<a xml:space="preserve"> <b/> </a>`, "<a><![CDATA[<x>]]></a>"} {
		m, e = XML(XMLRequest{s, "format"})
		if e != nil || m["output"] != s {
			t.Fatal(s, m, e)
		}
	}
}
