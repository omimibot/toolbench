package convert

import (
	"bytes"
	"image"
	"testing"
)

func TestWatermark(t *testing.T) {
	m := image.NewNRGBA(image.Rect(0, 0, 160, 80))
	b, _ := Encode(m, "png", 90)
	for _, pos := range []string{"bottom-right", "center", "tiled"} {
		out, e := Decode(b, Options{WatermarkText: "AB", WatermarkPos: pos, WatermarkOpacity: 50})
		if e != nil || bytes.Equal(out.Pix, m.Pix) {
			t.Fatal(pos, e)
		}
	}
	if _, e := Decode(b, Options{WatermarkText: "A", WatermarkOpacity: 9}); e == nil {
		t.Fatal("opacity")
	}
}
