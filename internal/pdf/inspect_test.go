package pdf

import "testing"

func TestInspect(t *testing.T) {
	b := []byte(`%PDF-1.7
1 0 obj <</Type/Pages>> endobj
2 0 obj <</Type /Page>> endobj
3 0 obj <</Title(One \(two\))/Author<FEFF00410042>/Creator(Test)/CreationDate(D:20260101)/Producer(A)/Subject(B)/ModDate(C)>> endobj
trailer <</Info 3 0 R>>`)
	m, e := Inspect(b)
	if e != nil || m.Bytes != len(b) || m.Pages != 1 || m.Version != "1.7" || len(m.Info) != 7 || m.Info["Author"] != "AB" || m.Info["Title"] != "One (two)" {
		t.Fatal(m, e)
	}
	m, e = Inspect(append(b, []byte("/Encrypt 4 0 R")...))
	if e != nil || !m.Encrypted || len(m.Info) != 0 {
		t.Fatal(m, e)
	}
	if _, e = Inspect(make([]byte, MaxInspectBytes+1)); e == nil {
		t.Fatal("oversized")
	}
}
