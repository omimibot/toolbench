package tools

import (
	"encoding/csv"
	"encoding/json"
	"strings"
	"testing"
)

func TestEntityGroups(t *testing.T) {
	r, e := Entities(Source{strings.Repeat("a@b.co https://example.com/a. 192.0.2.1:80 [2001:db8::1] 2001:db8:0::1 @dev #Go +1 (555) 123-4567, 300.0.0.0 ", 2)})
	if e != nil || len(r["counts"].(map[string]int)) != 7 {
		t.Fatal(e, r)
	}
	for _, n := range r["counts"].(map[string]int) {
		if n != 1 {
			t.Fatal(r)
		}
	}
}
func TestMockGenerators(t *testing.T) {
	r, _ := Mock(MockRequest{Mode: "slug", Input: "  My title! / A & B "})
	if r["output"] != "my-title-a-b" {
		t.Fatal(r)
	}
	r, _ = Mock(MockRequest{Mode: "lorem", Count: 20})
	if strings.Count(r["output"].(string), "\n\n") != 19 {
		t.Fatal(r)
	}
	r, _ = Mock(MockRequest{Mode: "dataset", Count: 200})
	var rows []M
	if json.Unmarshal([]byte(r["output"].(string)), &rows) != nil || len(rows) != 200 || len(rows[0]) != 8 || rows[0]["uuid"] == rows[1]["uuid"] {
		t.Fatal("JSON records")
	}
	r, _ = Mock(MockRequest{Mode: "dataset", Format: "csv", Count: 2})
	recs, e := csv.NewReader(strings.NewReader(r["output"].(string))).ReadAll()
	if e != nil || len(recs) != 3 || len(recs[0]) != 8 || recs[0][7] != "created_at" {
		t.Fatal(e, recs)
	}
	for _, q := range []MockRequest{{Mode: "dataset", Count: 201}, {Mode: "lorem", Count: 21}, {Mode: "dataset", Count: 0}} {
		if _, e := Mock(q); e == nil {
			t.Fatal(q)
		}
	}
}
