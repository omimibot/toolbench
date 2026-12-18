package vault

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"

	"github.com/omimibot/toolbench/internal/auth2fa"
)

func TestNotesMigration(t *testing.T) {
	path := filepath.Join(t.TempDir(), "vault.json")
	m := fast(t, path)
	must(t, m.Init("test"))
	token := unlock(t, m)
	a := auth2fa.Account{Name: "sample", Kind: "hotp", Secret: []byte("1234567890")}
	must(t, m.Add(token, []auth2fa.Account{a}))
	legacy, e := m.env.open(m.key, m.env.Payload)
	must(t, e)
	if legacy[0] != '[' {
		t.Fatal("unexpected account format")
	}
	must(t, m.Lock(token))
	token = unlock(t, m)
	n, e := m.EditNote(token, Note{Title: "private title", Body: "private body", Tags: []string{"private tag"}}, false)
	must(t, e)
	if n.UpdatedAt.IsZero() || n.ID == "" {
		t.Fatal(n)
	}
	_, e = m.Next(token, m.accounts[0].ID)
	must(t, e)
	must(t, m.Change(token, "test", "changed"))
	backup, e := m.Export(token)
	must(t, e)
	must(t, m.Lock(token))
	if len(m.notes) != 0 {
		t.Fatal("retained notes")
	}
	raw, e := os.ReadFile(path)
	must(t, e)
	if bytes.Contains(raw, []byte("private")) {
		t.Fatal("plaintext on disk")
	}
	for _, v := range []*Manager{fast(t, path), fast(t, "")} {
		if v.path == "" {
			must(t, v.Restore("", "changed", backup))
		}
		s, e := v.Unlock("changed")
		must(t, e)
		list, e := v.Notes(s)
		must(t, e)
		if len(list) != 1 || list[0].Body != n.Body || list[0].Tags[0] != "private tag" || v.accounts[0].Counter != 1 {
			t.Fatal("lost data")
		}
		edit := list[0]
		edit.Body = "new"
		_, e = v.EditNote(s, edit, false)
		must(t, e)
		if v.notes[0].Body != "new" {
			t.Fatal("edit lost")
		}
		_, e = v.EditNote(s, edit, true)
		must(t, e)
		if len(v.notes) != 0 {
			t.Fatal("delete lost")
		}
	}
}
