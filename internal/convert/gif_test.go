package convert

import (
	"bytes"
	"image"
	"image/gif"
	"testing"
)

func TestAnimatedGIF(t *testing.T) {
	var frames [][]byte
	for _, format := range []string{"png", "jpeg", "bmp", "gif"} {
		b, err := Encode(fixture(), format, 90)
		if err != nil {
			t.Fatal(err)
		}
		frames = append(frames, b)
	}
	opts := GIFOptions{Delay: 254, Loop: 3, Width: 2, Height: 2}
	b, err := AnimatedGIF(frames, opts)
	if err != nil {
		t.Fatal(err)
	}
	g, err := gif.DecodeAll(bytes.NewReader(b))
	if err != nil || len(g.Image) != 4 || g.LoopCount != 3 || g.Config.Width != 2 || g.Config.Height != 1 {
		t.Fatal(err, g)
	}
	for _, d := range g.Delay {
		if d != 25 {
			t.Fatal(d)
		}
	}
	for _, bad := range [][][]byte{frames[:1], make([][]byte, 31), {frames[0], nil}} {
		if _, err := AnimatedGIF(bad, opts); err == nil {
			t.Fatal("bad frames")
		}
	}
	for _, v := range []GIFOptions{{19, 0, 1, 1}, {5001, 0, 1, 1}, {250, -1, 1, 1}, {250, 1, 1281, 1}} {
		if _, err := AnimatedGIF(frames, v); err == nil {
			t.Fatal(v)
		}
	}
	large, _ := Encode(image.NewNRGBA(image.Rect(0, 0, 1280, 1280)), "png", 90)
	batch := make([][]byte, 16)
	for i := range batch {
		batch[i] = large
	}
	if _, err := AnimatedGIF(batch, GIFOptions{250, 0, 1280, 1280}); err == nil {
		t.Fatal("output limit")
	}
}
func TestCropPixels(t *testing.T) {
	b, _ := Encode(fixture(), "png", 90)
	m, err := Decode(b, Options{CropX: 2, CropY: 1, CropW: 1, CropH: 1})
	if err != nil || m.Rect != image.Rect(0, 0, 1, 1) || m.NRGBAAt(0, 0) != fixture().NRGBAAt(2, 1) {
		t.Fatal(m, err)
	}
	for _, o := range []Options{{CropX: 1}, {CropW: 1}, {CropX: -1, CropW: 1, CropH: 1}, {CropW: 3, CropH: 2, CropY: 1}} {
		if _, err := Decode(b, o); err == nil {
			t.Fatal(o)
		}
	}
}
