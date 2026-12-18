package pdf

import (
	"bytes"
	"compress/zlib"
	"fmt"
	"image"
	"io"
	"regexp"
	"strconv"
	"strings"
	"testing"

	"github.com/omimibot/toolbench/internal/convert"
)

func sample(f string, width int) []byte {
	m := image.NewNRGBA(image.Rect(0, 0, width, 1))
	copy(m.Pix, []byte{10, 20, 30, 128})
	b, _ := convert.Encode(m, f, 65)
	return b
}

func TestStructure(t *testing.T) {
	jpg := sample("jpeg", 2)
	images := [][]byte{sample("png", 1), jpg, sample("bmp", 3), sample("gif", 4)}
	b, e := Stitch(images, Options{})
	if e != nil {
		t.Fatal(e)
	}
	again, _ := Stitch(images, Options{})
	if !bytes.Equal(b, again) || !bytes.Contains(b, jpg) {
		t.Fatal("determinism or JPEG passthrough")
	}
	s := string(b)
	if !strings.HasPrefix(s, "%PDF-1.4") || !strings.HasSuffix(s, "%%EOF\n") || !strings.Contains(s, "/SMask ") || !strings.Contains(s, "/DCTDecode") || !strings.Contains(s, "/Kids [3 0 R 4 0 R 5 0 R 6 0 R ") {
		t.Fatal("structure")
	}
	var start, n int
	fmt.Sscanf(s[strings.LastIndex(s, "startxref"):], "startxref\n%d", &start)
	lines := strings.Split(s[start:], "\n")
	fmt.Sscanf(lines[1], "0 %d", &n)
	if lines[0] != "xref" || n < 15 || lines[2] != "0000000000 65535 f " || lines[n+2] != "trailer" {
		t.Fatal(lines)
	}
	for i := 1; i < n; i++ {
		l := lines[i+2]
		off, e := strconv.Atoi(l[:10])
		if e != nil || l[10:] != " 00000 n " || !strings.HasPrefix(s[off:], fmt.Sprintf("%d 0 obj\n", i)) {
			t.Fatal(i, l)
		}
		if i >= 3 && i <= 6 && !strings.Contains(strings.SplitN(s[off:], "endobj", 2)[0], fmt.Sprintf("/MediaBox [0 0 %d.000000 1.000000]", i-2)) {
			t.Fatal("page order")
		}
	}
	matches := regexp.MustCompile("/Length ([0-9]+) >>\nstream\n").FindAllStringSubmatchIndex(s, -1)
	if len(matches) < 9 {
		t.Fatal(len(matches))
	}
	for i, m := range matches {
		size, _ := strconv.Atoi(s[m[2]:m[3]])
		end := m[1] + size
		if !strings.HasPrefix(s[end:], "\nendstream\nendobj") {
			t.Fatal(i)
		}
		if i < 2 {
			z, err := zlib.NewReader(bytes.NewReader(b[m[1]:end]))
			if err != nil {
				t.Fatal(err)
			}
			pixels, err := io.ReadAll(z)
			z.Close()
			if err != nil || !bytes.Equal(pixels, [][]byte{{128}, {10, 20, 30}}[i]) {
				t.Fatal(pixels, err)
			}
		}
	}
}

func TestLimits(t *testing.T) {
	jpg := sample("jpeg", 2)
	q := 100
	for _, o := range []Options{{Quality: &q}, {Strip: true}, {Width: 4}, {Page: "letter", Orientation: "portrait", Fit: "fill", Margin: 72, Strip: true}} {
		b, e := Stitch([][]byte{jpg}, o)
		if e != nil || bytes.Contains(b, jpg) {
			t.Fatal(o, e)
		}
	}
	for _, o := range []Options{{Page: "foo"}, {Margin: 73}, {Orientation: "left"}, {Fit: "bad"}} {
		if _, e := Stitch([][]byte{jpg}, o); e == nil {
			t.Fatal(o)
		}
	}
	images := make([][]byte, 51)
	for i := range images {
		images[i] = jpg
	}
	if _, e := Stitch(images[:50], Options{Page: "a4"}); e != nil {
		t.Fatal(e)
	}
	for _, a := range [][][]byte{nil, images, {{1}}} {
		if _, e := Stitch(a, Options{}); e == nil {
			t.Fatal("capacity")
		}
	}
	if _, e := Stitch(images[:4], Options{Width: 7000}); e == nil || !strings.Contains(e.Error(), "budget") {
		t.Fatal(e)
	}
}
