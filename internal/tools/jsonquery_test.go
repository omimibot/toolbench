package tools

import (
	"reflect"
	"strings"
	"testing"
)

func TestJSONQuery(t *testing.T) {
	const doc = `{"a.b":[{"x":1},{"x":9007199254740993}]}`
	for path, n := range map[string]int{"$": 1, "$['a.b'][0].x": 1, "$..x": 2, "$['a.b'][*]": 2, "$.missing": 0} {
		m, e := JSONQuery(Request{Input: doc, Path: path})
		if e != nil || m["count"] != n {
			t.Fatal(path, m, e)
		}
	}
	m, e := JSONQuery(Request{Input: doc, Path: "$['a.b'][-1].x"})
	if e != nil {
		t.Fatal(e)
	}
	v := m["matches"].([]M)[0]
	if v["path"] != "$['a.b'][1].x" || v["formatted"] != "9007199254740993" {
		t.Fatal(v)
	}
	for _, r := range []Request{{Input: doc, Path: "$..*"}, {Input: "[]{}", Path: "$"}, {Input: strings.Repeat("[", 65) + strings.Repeat("]", 65), Path: "$"}, {Input: "[" + strings.Repeat("0,", 1000) + "0]", Path: "$[*]"}} {
		if _, e := JSONQuery(r); e == nil {
			t.Fatal("accepted invalid or excessive query")
		}
	}
}

func TestJSONDiff(t *testing.T) {
	m, e := JSONDiff(Request{Input: `{"k":[1,null],"z":true}`, Other: `{"k":[2],"z":true,"new":null}`})
	if e != nil || !reflect.DeepEqual(m["summary"], map[string]int{"added": 1, "removed": 1, "changed": 1}) {
		t.Fatal(m, e)
	}
	entries := m["entries"].([]M)
	if entries[0]["path"] != "$.k[0]" || entries[1]["path"] != "$.k[1]" || entries[2]["path"] != "$.new" {
		t.Fatal(entries)
	}
	if _, ok := entries[1]["old"]; !ok {
		t.Fatal("lost null")
	}
}
