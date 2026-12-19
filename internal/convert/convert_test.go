package convert

import (
	"bytes"
	"image"
	"image/color"
	"strings"
	"testing"
)

func fixture() *image.NRGBA {
	m := image.NewNRGBA(image.Rect(0, 0, 3, 2))
	m.SetNRGBA(0, 0, color.NRGBA{255, 30, 0, 255})
	m.SetNRGBA(2, 1, color.NRGBA{1, 2, 3, 128})
	return m
}

func TestFormats(t *testing.T) {
	for _, f := range []string{"png", "gif", "jpeg", "bmp"} {
		b, e := Encode(fixture(), f, 95)
		if e != nil {
			t.Fatal(e)
		}
		c, name, e := Inspect(b)
		if e != nil || name != f || c.Width != 3 || c.Height != 2 || !strings.HasPrefix(DataURI(f, b), "data:image/"+f+";base64,") {
			t.Fatal(f, c, e)
		}
		m, e := Decode(b, Options{})
		if e != nil {
			t.Fatal(e)
		}
		if f == "gif" && m.NRGBAAt(1, 0).A != 0 {
			t.Fatal("GIF transparency")
		}
		if (f == "bmp" || f == "png") && !bytes.Equal(m.Pix, fixture().Pix) {
			t.Fatal(f, m.Pix)
		}
	}
	for _, q := range []int{0, 101} {
		if _, e := Encode(fixture(), "jpeg", q); e == nil {
			t.Fatal(q)
		}
	}
}

func TestTransforms(t *testing.T) {
	b, _ := Encode(fixture(), "png", 90)
	m, e := Decode(b, Options{Width: 6, Preserve: true})
	if e != nil || m.Rect.Dy() != 4 {
		t.Fatal(e)
	}
	if p := m.NRGBAAt(1, 0); p.R != 255 || p.G != 30 || p.A != 191 {
		t.Fatal(p)
	}
	for i, point := range []image.Point{{0, 0}, {1, 0}, {2, 1}, {0, 2}} {
		m, e := Decode(b, Options{Rotate: i * 90, Grayscale: true})
		if e != nil {
			t.Fatal(e)
		}
		if p := m.NRGBAAt(point.X, point.Y); p.R != p.G || p.R != p.B || p.A != 255 {
			t.Fatal(p)
		}
	}
	m, _ = Decode(b, Options{Horizontal: true, Vertical: true})
	if m.NRGBAAt(2, 1).R != 255 {
		t.Fatal("flip")
	}
	for _, o := range []Options{{Width: -1}, {Rotate: 45}, {Width: 8193}, {Width: 5001, Height: 5000}} {
		if _, e := Decode(b, o); e == nil {
			t.Fatal(o)
		}
	}
}

func TestBMP(t *testing.T) {
	b, _ := EncodeBMP(fixture(), 24)
	if len(b) != 78 {
		t.Fatal(len(b))
	}
	le.PutUint32(b[22:], 0xfffffffe)
	m, e := Decode(b, Options{})
	if e != nil || m.NRGBAAt(0, 1).R != 255 || m.NRGBAAt(2, 0).A != 255 {
		t.Fatal(e)
	}
	for i, v := range map[int]uint32{2: 77, 10: 53, 14: 108, 18: 8193, 22: 0x80000000, 26: 0, 28: 8, 30: 3, 34: 18} {
		x := bytes.Clone(b)
		le.PutUint32(x[i:], v)
		if _, e := Decode(x, Options{}); e == nil {
			t.Fatal(i)
		}
	}
	for _, x := range [][]byte{b[:53], b[:77], make([]byte, MaxBytes+1)} {
		if _, e := Decode(x, Options{}); e == nil {
			t.Fatal("accepted invalid input")
		}
	}
	if valid(5001, 5000) || !valid(5000, 5000) || valid(0, 1) || valid(1, 8193) {
		t.Fatal("bounds")
	}
}

func FuzzBMP(f *testing.F) {
	for _, bits := range []int{24, 32} {
		b, _ := EncodeBMP(fixture(), bits)
		f.Add(b)
	}
	f.Fuzz(func(t *testing.T, b []byte) {
		if !bytes.HasPrefix(b, []byte("BM")) {
			return
		}
		if m, e := Decode(b, Options{}); e == nil {
			x, _ := EncodeBMP(m, 32)
			n, e := Decode(x, Options{})
			if len(x) <= MaxBytes && (e != nil || !bytes.Equal(n.Pix, m.Pix)) {
				t.Fatal(e)
			}
		}
	})
}

func TestInvalidImages(t *testing.T) {
	for _, m := range []*image.NRGBA{nil, {}} {
		if _, e := Palette(m); e == nil {
			t.Error("palette")
		}
		if _, e := Favicon(m); e == nil {
			t.Error("favicon")
		}
		if _, e := EncodeBMP(m, 24); e == nil {
			t.Error("BMP")
		}
		if _, e := Encode(m, "png", 100); e == nil {
			t.Error("PNG")
		}
	}
	m := image.NewNRGBA(image.Rect(2, 3, 4, 5))
	m.SetNRGBA(2, 3, color.NRGBA{R: 255, A: 255})
	if sample(m, 0, 0).R != 255 {
		t.Fatal("offset image")
	}
}
