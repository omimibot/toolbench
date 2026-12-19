package convert

import (
	"archive/zip"
	"bytes"
	"encoding/binary"
	"encoding/json"
	"image"
	"image/color"
	"image/png"
	"io"
	"strings"
	"testing"
)

func TestPalette(t *testing.T) {
	m := image.NewNRGBA(image.Rect(0, 0, 4, 1))
	if _, e := Palette(m); e == nil {
		t.Fatal("empty image")
	}
	m.SetNRGBA(0, 0, color.NRGBA{255, 0, 0, 255})
	m.SetNRGBA(1, 0, color.NRGBA{255, 0, 0, 255})
	m.SetNRGBA(2, 0, color.NRGBA{0, 0, 255, 255})
	d, e := Palette(m)
	if e != nil || len(d.Colors) != 2 || d.Colors[0] != (Swatch{"#FF0000", "rgb(255, 0, 0)", "hsl(0, 100%, 50%)", 66.67}) || !strings.Contains(d.CSS, "--color-2: #0000FF;") {
		t.Fatal(d, e)
	}
}
func TestFaviconBundle(t *testing.T) {
	b, e := Favicon(fixture())
	if e != nil {
		t.Fatal(e)
	}
	z, e := zip.NewReader(bytes.NewReader(b), int64(len(b)))
	if e != nil {
		t.Fatal(e)
	}
	files := map[string][]byte{}
	for _, f := range z.File {
		r, e := f.Open()
		if e != nil {
			t.Fatal(e)
		}
		files[f.Name], e = io.ReadAll(r)
		r.Close()
		if e != nil {
			t.Fatal(e)
		}
	}
	if !json.Valid(files["site.webmanifest"]) || !bytes.Contains(files["links.html"], []byte("<link")) {
		t.Fatal("missing metadata")
	}
	for name, n := range map[string]int{"favicon-16x16.png": 16, "favicon-32x32.png": 32, "apple-touch-icon.png": 180, "icon-192.png": 192, "icon-512.png": 512} {
		m, e := png.Decode(bytes.NewReader(files[name]))
		if e != nil || m.Bounds() != image.Rect(0, 0, n, n) {
			t.Fatal(name, e)
		}
	}
	ico := files["favicon.ico"]
	if len(ico) < 38 || !bytes.Equal(ico[:6], []byte{0, 0, 1, 0, 2, 0}) {
		t.Fatal("bad ICO")
	}
	for i, name := range []string{"favicon-16x16.png", "favicon-32x32.png"} {
		entry := ico[6+i*16:]
		n := binary.LittleEndian.Uint32(entry[8:])
		offset := binary.LittleEndian.Uint32(entry[12:])
		if entry[0] != byte(16<<i) || entry[1] != entry[0] || !bytes.Equal(ico[offset:offset+n], files[name]) {
			t.Fatal(name)
		}
	}
}
