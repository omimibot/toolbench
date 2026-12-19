package qrcode

import (
	"bytes"
	"crypto/sha256"
	"encoding/xml"
	"fmt"
	"image/png"
	"strings"
	"testing"
)

// Reference matrices from python-qrcode 8.3.1, byte mode, mask 3,
// no border. Versions 8–10 exercise unequal block sizes.
func TestSymbols(t *testing.T) {
	hashes := []string{
		"92f34ea2022f62654f500fbf847b139fe292c4b293c53849c09d28bf96b2d8a7",
		"95344ff4fa019263c1b3ea76c81a5bdbaa41e705d641b15665cc972d8b6c324a",
		"fa07c5f10827297642acd9684e71cbb86d00ed4b045b2414c036c0ebba6104c1",
		"41996792de039ddda6215e435e28a69748e7326d4cc3a84d50792ce3cfbbcb37",
		"cbc06785d8daea990cf3ac43307bb2458b644cb5661026caf3dee3372322e565",
		"f3a1f9a6f49e6f7b2c1221b49318101089a3255a76853a2e1e5bc8cc71b4923c",
		"7590d3832c53b72c7cff22f8c077aa0e0faa601e5605b2f6db8646d78ff7dc0b",
		"17d2736679f8140f44c63e573d95c420c028e9366cf80ab75b459dc44b832faa",
		"095f79ad64aa0a892644ced73eec6a04c02e14f61634303a48e15a4651f5cc5a",
		"f22ce6c5757c70d8d49f2ca785ae8bd52e8a029ea4d3755dfa9c3431290fbba3",
	}
	for i, n := range []int{14, 26, 42, 62, 84, 106, 122, 152, 180, 213} {
		v := i + 1
		p := bytes.Repeat([]byte("a"), n)
		c, e := Encode(p)
		if e != nil || c.Version != v {
			t.Fatal(v, e)
		}
		w := words(v, p)
		a := matrix(v, 3, w)
		b := make([]byte, len(a))
		for j, d := range a {
			if d {
				b[j] = 1
			}
		}
		if fmt.Sprintf("%x", sha256.Sum256(b)) != hashes[i] {
			t.Error("matrix", v)
		}
		for m := 0; m < 8; m++ {
			if penalty(matrix(v, m, w), 17+4*v) < penalty(c.modules, 17+4*v) {
				t.Error("mask", v)
			}
		}
		next, e := Encode(append(p, 0))
		if v == 10 {
			if e != ErrCapacity {
				t.Fatal(e)
			}
		} else if e != nil || next.Version != v+1 {
			t.Fatal(v)
		}
	}
}

func TestRender(t *testing.T) {
	c, _ := Encode([]byte("PRIVATE<&>"))
	s := c.SVG()
	if strings.Contains(s, "PRIVATE") || strings.Contains(s, "<!--") || xml.Unmarshal([]byte(s), new(struct{})) != nil {
		t.Fatal("SVG")
	}
	b, e := c.PNG(4)
	if e != nil {
		t.Fatal(e)
	}
	img, e := png.Decode(bytes.NewReader(b))
	if e != nil || img.Bounds().Dx() != 116 {
		t.Fatal(e)
	}
	for y := 0; y < 116; y++ {
		for x := 0; x < 116; x++ {
			r, _, _, _ := img.At(x, y).RGBA()
			i, j := x/4-4, y/4-4
			if (r == 0) != (i >= 0 && i < 21 && j >= 0 && j < 21 && c.modules[j*21+i]) {
				t.Fatal(i, j)
			}
		}
	}
	if _, e = c.PNG(0); e == nil {
		t.Fatal("scale")
	}
}
func TestInvalidSymbol(t *testing.T) {
	for _, c := range []*Code{nil, {}, {Version: 1}} {
		if _, err := c.PNG(1); err == nil || c.SVG() != "" {
			t.Fatal(c)
		}
	}
}
