package tools

import (
	"os"
	"path/filepath"
	"testing"
)

func putFixture(t *testing.T, dir, name, s string) {
	t.Helper()
	path := filepath.Join(dir, name)
	if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(s), 0600); err != nil {
		t.Fatal(err)
	}
}
func TestSearch(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"sub/a.go", ".hidden.go", ".git/a.go", "node_modules/a.go", "other.txt"} {
		putFixture(t, root, name, "first\r\n  Foo. foo.")
	}
	putFixture(t, root, "binary.go", "foo.\x00")
	os.Symlink(filepath.Join(root, "sub/a.go"), filepath.Join(root, "link.go"))
	q := SearchRequest{Path: root, Query: "foo.", CaseInsensitive: true, Glob: "*.go"}
	d, e := Search(q)
	if e != nil || d["files_scanned"] != 1 || len(d["matches"].([]M)) != 2 {
		t.Fatal(d, e)
	}
	m := d["matches"].([]M)[0]
	if m["file"] != "sub/a.go" || m["line"] != 2 || m["column"] != 3 {
		t.Fatal(m)
	}
	q.SkipHidden = new(bool)
	q.Regex = true
	q.Query = "^ +foo"
	d, e = Search(q)
	if e != nil || len(d["matches"].([]M)) != 2 {
		t.Fatal(d, e)
	}
	q.MaxMatches = 1
	d, e = Search(q)
	if e != nil || d["truncated"] != true || len(d["matches"].([]M)) != 1 {
		t.Fatal(d, e)
	}
	q.MaxFileBytes = 1
	d, e = Search(q)
	if e != nil || d["files_scanned"] != 0 {
		t.Fatal(d, e)
	}
	q.Query = "["
	if _, e = Search(q); e == nil {
		t.Fatal("accepted invalid regex")
	}
	q.Regex = false
	q.Glob = "["
	if _, e = Search(q); e == nil {
		t.Fatal("accepted invalid glob")
	}
}
