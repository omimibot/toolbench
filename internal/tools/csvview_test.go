package tools

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestCSVExplore(t *testing.T) {
	for _, sep := range []string{",", "\t", ";", "|"} {
		q := CSVRequest{Input: strings.ReplaceAll("group,score\nA,10\nb,2\na,3\nA,\n", ",", sep), Search: "a", SearchColumn: "group", SortColumn: "score", Order: "desc", Export: "json"}
		d, e := CSVExplore(q)
		if e != nil || d["matched"] != 3 || d["delimiter"] != sep {
			t.Fatal(d, e)
		}
		st := d["stats"].([]M)[1]
		if st["unique"] != 2 || st["non_empty"] != 2 || st["min"] != 3.0 || st["max"] != 10.0 || st["sum"] != 13.0 || st["mean"] != 6.5 {
			t.Fatal(st)
		}
		var rows []map[string]string
		if json.Unmarshal([]byte(d["export"].(string)), &rows) != nil || len(rows) != 3 || rows[0]["score"] != "10" {
			t.Fatal(rows)
		}
	}
	q := CSVRequest{Input: "a;b\n" + strings.Repeat("\"x|y\";2\n", 5001), Delimiter: "semicolon", Export: "markdown"}
	d, e := CSVExplore(q)
	if e != nil || d["total"] != 5000 || d["truncated"] != true || len(d["rows"].([][]string)) != 200 || strings.Count(d["export"].(string), `x\|y`) != 5000 {
		t.Fatal(e)
	}
	q.Export = "csv"
	d, e = CSVExplore(q)
	if e != nil || strings.Count(d["export"].(string), "x|y,2") != 5000 {
		t.Fatal(e)
	}
	for _, bad := range []string{"", "a;a\nx;y", "a;b\n1", "\"broken"} {
		q.Input = bad
		if _, e := CSVExplore(q); e == nil {
			t.Error(bad)
		}
	}
}

func TestCSVHeaderPunctuation(t *testing.T) {
	d, e := CSVExplore(CSVRequest{Input: "Last, First;Score\nAda;3\nBob;12", SortColumn: "Score"})
	if e != nil || d["delimiter"] != ";" || d["rows"].([][]string)[0][1] != "3" {
		t.Fatal(d, e)
	}
}
