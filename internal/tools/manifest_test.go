package tools

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestManifest(t *testing.T) {
	root := t.TempDir()
	putFixture(t, root, "sub/a b", "abc")
	linked := os.Symlink(filepath.Join(root, "sub"), filepath.Join(root, "alias")) == nil
	q := ManifestRequest{Path: root, Mode: "generate"}
	d, e := Manifest(q)
	const sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  "
	if e != nil || d["manifest"] != sum+"sub/a b\n" || d["bytes"] != int64(3) {
		t.Fatal(d, e)
	}
	q.Mode = "verify"
	q.Manifest = d["manifest"].(string) + strings.Repeat("0", 64) + " *sub/a b\r\n"
	for _, p := range []string{"missing", "../escape", "/abs", "C:\\demo", "sub/../a", "sub"} {
		q.Manifest += sum + p + "\n"
	}
	unsafe := 5
	if linked {
		q.Manifest += sum + "alias/a b"
		unsafe++
	}
	d, e = Manifest(q)
	if e != nil {
		t.Fatal(e)
	}
	counts := d["counts"].(map[string]int)
	if counts["UNSAFE"] != unsafe || counts["OK"] != 1 || counts["MISMATCH"] != 1 || counts["MISSING"] != 1 {
		t.Fatal(d)
	}
	for _, q.Manifest = range []string{"", "bad", strings.Repeat("z", 64) + "  invalid"} {
		if _, e = Manifest(q); e == nil {
			t.Fatal(q)
		}
	}
}

func TestLinkedAncestor(t *testing.T) {
	root := t.TempDir()
	putFixture(t, root, "real/sub/a", "abc")
	if err := os.Symlink(filepath.Join(root, "real"), filepath.Join(root, "alias")); err != nil {
		t.Skip(err)
	}
	path := filepath.Join(root, "alias", "sub")
	if _, err := Search(SearchRequest{Path: path, Query: "abc"}); err == nil {
		t.Error("search crossed link")
	}
	if _, err := Manifest(ManifestRequest{Path: path, Mode: "generate"}); err == nil {
		t.Error("manifest crossed link")
	}
	if _, err := Duplicates(Request{Path: path}); err == nil {
		t.Error("duplicates crossed link")
	}
}
func TestJournalPaths(t *testing.T) {
	for _, s := range []string{".", "a/../b", "../file", "x:stream", "file."} {
		if safeRelative(s) {
			t.Error(s)
		}
	}
}
func TestForensicLimit(t *testing.T) {
	got, e := Forensics(Request{Input: strings.Repeat("flag{a} flag{b} flag{c}\n", 70)})
	if e != nil || len(got["flags"].([]string)) != 200 {
		t.Fatal(e, got)
	}
}
