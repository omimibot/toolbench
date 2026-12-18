package convert

import (
	"errors"
	"image"
	"image/color"
	"image/draw"

	"github.com/omimibot/toolbench/internal/bitmap"
)

func watermark(m *image.NRGBA, o Options) error {
	text := o.WatermarkText
	if text == "" {
		return nil
	}
	if o.WatermarkOpacity == 0 {
		o.WatermarkOpacity = 60
	}
	if len(text) > 128 || !bitmap.Valid(text) || o.WatermarkOpacity < 10 || o.WatermarkOpacity > 100 {
		return errors.New("use up to 128 printable ASCII characters and 10–100% opacity")
	}
	w, h := m.Rect.Dx(), m.Rect.Dy()
	cols := 6*len(text) - 1
	scale := min(w/cols, h/7, max(1, min(w, h)/180))
	if scale == 0 {
		return errors.New("watermark does not fit this image")
	}
	tw, th := cols*scale, 7*scale
	pad := min(3*scale, (w-tw)/2, (h-th)/2)
	stamp := func(x, y int) {
		for _, shade := range []uint8{0, 255} {
			offset := 0
			if shade == 0 {
				offset = scale
			}
			ink := image.NewUniform(color.NRGBA{shade, shade, shade, uint8(o.WatermarkOpacity * 255 / 100)})
			for j := 0; j < 7; j++ {
				for i := 0; i < cols; i++ {
					if bitmap.Pixel(text, i, j) {
						a, b := x+i*scale+offset, y+j*scale+offset
						draw.Draw(m, image.Rect(a, b, a+scale, b+scale), ink, image.Point{}, draw.Over)
					}
				}
			}
		}
	}
	switch o.WatermarkPos {
	case "", "bottom-right":
		stamp(w-tw-pad, h-th-pad)
	case "center":
		stamp((w-tw)/2, (h-th)/2)
	case "tiled":
		for y := pad; y+th <= h; y += th * 3 {
			for x := pad; x+tw <= w; x += tw + 12*scale {
				stamp(x, y)
			}
		}
	default:
		return errors.New("invalid watermark position")
	}
	return nil
}
