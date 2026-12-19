package convert

import (
	"bytes"
	"errors"
	"image"
	"image/color/palette"
	"image/draw"
	"image/gif"
)

type GIFOptions struct {
	Delay  int `json:"delay_ms"`
	Loop   int `json:"loop_count"`
	Width  int `json:"max_width"`
	Height int `json:"max_height"`
}

func AnimatedGIF(frames [][]byte, o GIFOptions) ([]byte, error) {
	if len(frames) < 2 || len(frames) > 30 || o.Delay < 20 || o.Delay > 5000 || o.Loop < 0 || o.Loop > 65535 || o.Width < 1 || o.Height < 1 || o.Width > 1280 || o.Height > 1280 {
		return nil, errors.New("invalid GIF settings or frame count")
	}
	var budget Budget
	var canvas image.Rectangle
	opts := make([]Options, len(frames))
	for i, b := range frames {
		c, _, err := Inspect(b)
		if err != nil {
			return nil, err
		}
		opts[i] = Options{Width: min(c.Width, o.Width), Height: min(c.Height, o.Height), Preserve: true}
		if err = budget.reserve(len(b), c, opts[i]); err != nil {
			return nil, err
		}
		w, h, _ := opts[i].Size(c)
		canvas = canvas.Union(image.Rect(0, 0, w, h))
	}
	if canvas.Dx()*canvas.Dy()*len(frames) > MaxPixels {
		return nil, errors.New("animation exceeds 25 million output pixels")
	}
	g := gif.GIF{LoopCount: o.Loop}
	for i, b := range frames {
		m, err := Decode(b, opts[i])
		if err != nil {
			return nil, err
		}
		dst := image.NewPaletted(canvas, palette.Plan9)
		offset := canvas.Max.Sub(m.Rect.Max).Div(2)
		draw.FloydSteinberg.Draw(dst, m.Rect.Add(offset), m, image.Point{})
		g.Image = append(g.Image, dst)
		g.Delay = append(g.Delay, (o.Delay+5)/10)
	}
	var buf bytes.Buffer
	err := gif.EncodeAll(&buf, &g)
	return buf.Bytes(), err
}
