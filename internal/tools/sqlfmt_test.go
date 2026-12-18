package tools

import (
	"strings"
	"testing"
)

func TestSQLLex(t *testing.T) {
	for _, q := range []SQLInput{{Dialect: "postgresql", Input: "with a as (select $$a from$$) select * from a left join b on a.x=b.x -- hello\nwhere y='It''s fine' group by y order by y limit 1"}, {Dialect: "mysql", Input: "select `from` # from\nfrom x"}, {Dialect: "sqlite", Input: "select [from] /* Keep */ from t"}} {
		r, e := SQL(q)
		if e != nil {
			t.Fatal(e)
		}
		s := r["output"].(string)
		if !strings.Contains(s, "\nFROM ") || !strings.Contains(s, "from") {
			t.Fatal(s)
		}
		q.Input = s
		q.Case = "lower"
		q.Mode = "minify"
		m, e := SQL(q)
		if e != nil || strings.Contains(m["output"].(string), "SELECT") {
			t.Fatal(m, e)
		}
	}
	if _, e := SQL(SQLInput{Input: "select 'oops"}); e == nil {
		t.Fatal("accepted broken SQL")
	}
}
