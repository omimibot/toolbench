package pdf

import (
	"bytes"
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"testing"
)

func TestDocumentOffsets(t *testing.T) {
	q := Document{Input: "# Title (x)\\\n## Test\n### Third\n- Bullet\n1. One\n---\n```\n  code\n```\n" + strings.Repeat("longword", 1000), Margin: 48, Page: "letter"}
	b, err := TextPDF(q)
	if err != nil {
		t.Fatal(err)
	}
	again, _ := TextPDF(q)
	if !bytes.Equal(b, again) {
		t.Fatal("unstable PDF")
	}
	s := string(b)
	pages := strings.Count(s, "/Type /Page ")
	if pages < 2 {
		t.Fatal("no wrap")
	}
	for _, want := range []string{"%PDF-1.4", "/MediaBox [0 0 612 792]", `Title \(x\)\\`, "/F3 10 Tf", "/F2 22 Tf", "/F2 18 Tf", "/F2 14 Tf", "/Helvetica-Bold", "/Courier", " l S", "\x95 Bullet", "1. One", "%%EOF\n"} {
		if !strings.Contains(s, want) {
			t.Fatal(want)
		}
	}
	for i := 1; i <= pages; i++ {
		if !strings.Contains(s, fmt.Sprintf("(Page %d / %d)", i, pages)) {
			t.Fatal(i)
		}
	}
	start := strings.Index(s, "xref\n")
	n := 6 + pages*2
	var expected strings.Builder
	fmt.Fprintf(&expected, "xref\n0 %d\n0000000000 65535 f \n", n)
	for i := 1; i < n; i++ {
		pos := strings.Index(s, fmt.Sprintf("\n%d 0 obj\n", i))
		if pos < 0 {
			t.Fatal(i)
		}
		fmt.Fprintf(&expected, "%010d 00000 n \n", pos+1)
	}
	fmt.Fprintf(&expected, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", n, start)
	if start < 0 || s[start:] != expected.String() {
		t.Fatal("xref mismatch")
	}
	matches := regexp.MustCompile("/Length ([0-9]+) >>\nstream\n").FindAllStringSubmatchIndex(s, -1)
	if len(matches) != pages {
		t.Fatal("stream count")
	}
	for _, m := range matches {
		size, _ := strconv.Atoi(s[m[2]:m[3]])
		if !strings.HasPrefix(s[m[1]+size:], "\nendstream\nendobj") {
			t.Fatal("incorrect stream length")
		}
	}
}
func TestPlainPDF(t *testing.T) {
	b, e := TextPDF(Document{Input: "# hello\x00界", Mode: "text"})
	if e != nil || !bytes.Contains(b, []byte("(# hello??)")) {
		t.Fatal(e)
	}
	for _, q := range []Document{{}, {Input: "x", Margin: -1}, {Input: "x", Page: "a3"}, {Input: strings.Repeat("\n", 30000) + "x"}} {
		if _, e := TextPDF(q); e == nil {
			t.Fatal("invalid document")
		}
	}
}
