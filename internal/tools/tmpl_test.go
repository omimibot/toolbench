package tools

import "testing"

func TestTemplate(t *testing.T) {
	q := TemplateRequest{Template: "{{ user.id }} ${X} {{a}} {{a}} {{ .Call }}", Data: `{"user":{"id":9007199254740993},"X":"{{a}}"}`}
	d, e := Template(q)
	if e != nil || d["output"] != "9007199254740993 {{a}} {{a}} {{a}} {{ .Call }}" || d["replaced_count"] != 2 || len(d["missing_keys"].([]string)) != 1 {
		t.Fatal(d, e)
	}
	q.Strict = true
	if _, e = Template(q); e == nil {
		t.Fatal("missing strict error")
	}
	q.Template = "${X} {{X}}"
	q.Data = "# vars\nexport X='a=b'"
	d, e = Template(q)
	if e != nil || d["output"] != "a=b a=b" {
		t.Fatal(d, e)
	}
	for _, q.Data = range []string{"{", "oops", "{} {}"} {
		if _, e = Template(q); e == nil {
			t.Fatal(q)
		}
	}
}
