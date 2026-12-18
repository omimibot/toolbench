package tools

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func fixture(t *testing.T, names ...string) (*Renamer, RenameRequest) {
	t.Helper()
	root := t.TempDir()
	for _, n := range names {
		p := filepath.Join(root, n)
		if e := os.MkdirAll(filepath.Dir(p), 0700); e != nil {
			t.Fatal(e)
		}
		if e := os.WriteFile(p, []byte(n), 0600); e != nil {
			t.Fatal(e)
		}
	}
	return &Renamer{Journal: filepath.Join(t.TempDir(), "undo.json")}, RenameRequest{Path: root}
}
func verifyFile(t *testing.T, p, s string) {
	t.Helper()
	b, e := os.ReadFile(p)
	if e != nil || string(b) != s {
		t.Fatal(p, string(b), e)
	}
}
func applyPreview(t *testing.T, r *Renamer, q RenameRequest) {
	t.Helper()
	m, e := r.Run("preview", q)
	if e != nil || m["ready"] != true {
		t.Fatal(m, e)
	}
	if _, e = r.Run("apply", RenameRequest{Preview: m["preview"].(string)}); e != nil {
		t.Fatal(e)
	}
}
func TestRenameSwap(t *testing.T) {
	r, q := fixture(t, "ab", "ba")
	q.Regex = true
	q.Find = "(.)(.)"
	q.Replace = "$2$1"
	applyPreview(t, r, q)
	verifyFile(t, filepath.Join(q.Path, "ab"), "ba")
	r = &Renamer{Journal: r.Journal}
	if h, e := r.Run("history", RenameRequest{}); e != nil || h["available"] != true {
		t.Fatal(h, e)
	}
	if _, e := r.Run("undo", RenameRequest{}); e != nil {
		t.Fatal(e)
	}
	verifyFile(t, filepath.Join(q.Path, "ab"), "ab")
	if _, e := r.Run("undo", RenameRequest{}); e == nil {
		t.Fatal("double undo")
	}
}
func TestRenameNested(t *testing.T) {
	r, q := fixture(t, "docs/notes/a.txt")
	q.Recursive = true
	q.IncludeDirs = true
	q.Case = "upper"
	q.Template = "{n:03}-{name}{ext}"
	applyPreview(t, r, q)
	verifyFile(t, filepath.Join(q.Path, "001-DOCS/002-NOTES/003-A.TXT"), "docs/notes/a.txt")
	if _, e := r.Run("undo", q); e != nil {
		t.Fatal(e)
	}
	verifyFile(t, filepath.Join(q.Path, "docs/notes/a.txt"), "docs/notes/a.txt")
}
func TestRenameNestedFileChanged(t *testing.T) {
	r, q := fixture(t, "docs/notes/a.txt")
	q.Recursive, q.IncludeDirs = true, true
	q.Template = "{n}-{name}{ext}"
	m, err := r.Run("preview", q)
	if err != nil || m["ready"] != true {
		t.Fatal(m, err)
	}

	// Keep names and sizes identical so only the file timestamp invalidates the preview.
	path := filepath.Join(q.Path, "docs/notes/a.txt")
	stamp := time.Unix(1000000000, 0)
	if err := os.Chtimes(path, stamp, stamp); err != nil {
		t.Fatal(err)
	}
	if _, err := r.Run("apply", RenameRequest{Preview: m["preview"].(string)}); err == nil || err.Error() != "directory changed, preview again" {
		t.Fatalf("expected stale preview rejection, got %v", err)
	}
	verifyFile(t, path, "docs/notes/a.txt")
}

func TestRenameGuards(t *testing.T) {
	r, q := fixture(t, "a", "B", "dir/x")
	q.Find = "a"
	q.Replace = "b"
	for _, s := range []string{"b", "dir", "../escape", "..", ""} {
		q.Replace = s
		m, e := r.Run("preview", q)
		if e != nil || m["ready"] != false || len(m["rows"].([]change)) != 2 {
			t.Fatal(m, e)
		}
		if _, e = r.Run("apply", q); e == nil {
			t.Fatal("applied without preview")
		}
	}
	q.Replace = "new"
	m, _ := r.Run("preview", q)
	if e := os.WriteFile(filepath.Join(q.Path, "new"), nil, 0600); e != nil {
		t.Fatal(e)
	}
	if _, e := r.Run("apply", RenameRequest{Preview: m["preview"].(string)}); e == nil {
		t.Fatal("stale preview")
	}
	verifyFile(t, filepath.Join(q.Path, "a"), "a")
	if os.Symlink(q.Path, filepath.Join(q.Path, "link")) == nil {
		if _, e := r.Run("preview", q); e == nil || !strings.Contains(e.Error(), "symlink") {
			t.Fatal(e)
		}
	}
}
func TestRenameRollback(t *testing.T) {
	r, q := fixture(t, "a", "b")
	q.Template = "{n}"
	r.Journal = filepath.Join(t.TempDir(), "file", "undo")
	m, e := r.Run("preview", q)
	if e != nil {
		t.Fatal(e)
	}
	// Force journal creation failure outside the batch.
	if e = os.WriteFile(filepath.Dir(r.Journal), nil, 0600); e != nil {
		t.Fatal(e)
	}
	if _, e = r.Run("apply", RenameRequest{Preview: m["preview"].(string)}); e == nil {
		t.Fatal("missing journal")
	}
	verifyFile(t, filepath.Join(q.Path, "a"), "a")
	verifyFile(t, filepath.Join(q.Path, "b"), "b")
}
