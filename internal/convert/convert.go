// Package convert bounds untrusted images before allocating pixel buffers.
package convert

import (
	"bytes"
	"encoding/base64"
	"errors"
	"image"
	"image/color"
	"image/draw"
	"image/gif"
	"image/jpeg"
	"image/png"
	"math"
)

const MaxBytes = 16 << 20
const MaxPixels = 25000000

var bounds = errors.New("image exceeds 16 MiB, 8192 per side or 25 million pixels")

func valid(w, h int) bool { return w > 0 && h > 0 && w <= 8192 && h <= 8192 && w <= MaxPixels/h }
func Inspect(b []byte) (image.Config, string, error) {
	if len(b) > MaxBytes {
		return image.Config{}, "", bounds
	}
	c, f, e := image.DecodeConfig(bytes.NewReader(b))
	if e == nil && !valid(c.Width, c.Height) {
		e = bounds
	}
	switch f {
	case "png", "jpeg", "gif", "bmp":
	default:
		return c, f, image.ErrFormat
	}
	return c, f, e
}

type Options struct {
	CropX int `json:"crop_x"`
	CropY int `json:"crop_y"`
	CropW int `json:"crop_w"`
	CropH int `json:"crop_h"`

	WatermarkText         string `json:"watermark_text"`
	WatermarkPos          string `json:"watermark_pos"`
	WatermarkOpacity      int    `json:"watermark_opacity"`
	Width, Height, Rotate int
	Preserve              bool `json:"preserve_aspect"`
	Horizontal            bool `json:"flip_horizontal"`
	Vertical              bool `json:"flip_vertical"`
	Grayscale             bool
}

func (o Options) Size(c image.Config) (int, int, error) {
	if o.CropX != 0 || o.CropY != 0 || o.CropW != 0 || o.CropH != 0 {
		if o.CropX < 0 || o.CropY < 0 || o.CropW <= 0 || o.CropH <= 0 || o.CropX > c.Width-o.CropW || o.CropY > c.Height-o.CropH {
			return 0, 0, errors.New("crop must be a positive rectangle inside the image")
		}
		c.Width, c.Height = o.CropW, o.CropH
	}
	w, h := o.Width, o.Height
	if w < 0 || h < 0 || w > 8192 || h > 8192 || o.Rotate < 0 || o.Rotate > 270 || o.Rotate%90 != 0 || !valid(c.Width, c.Height) {
		return 0, 0, errors.New("invalid dimensions or rotation")
	}
	if w+h == 0 {
		w, h = c.Width, c.Height
	} else if w == 0 || h == 0 || o.Preserve {
		if w == 0 || h != 0 && w*c.Height > h*c.Width {
			w = max(1, (h*c.Width+c.Height/2)/c.Height)
		} else {
			h = max(1, (w*c.Height+c.Width/2)/c.Width)
		}
	}
	if !valid(w, h) {
		return 0, 0, bounds
	}
	return w, h, nil
}

// Budget charges eight bytes per source and transformed pixel, plus encoded data.
type Budget int64

func (b *Budget) Reserve(data []byte, o Options) error {
	c, _, e := Inspect(data)
	if e != nil {
		return e
	}
	return b.reserve(len(data), c, o)
}
func (b *Budget) reserve(size int, c image.Config, o Options) error {
	w, h, e := o.Size(c)
	if e != nil {
		return e
	}
	cost := Budget(size + 8*(c.Width*c.Height+w*h))
	if cost > 512<<20-*b {
		return errors.New("aggregate image budget exceeded")
	}
	*b += cost
	return nil
}

func Decode(data []byte, o Options) (*image.NRGBA, error) {
	c, _, e := Inspect(data)
	if e != nil {
		return nil, e
	}
	w, h, e := o.Size(c)
	if e != nil {
		return nil, e
	}
	src, _, e := image.Decode(bytes.NewReader(data))
	if e != nil {
		return nil, e
	}
	if o.CropW > 0 {
		c.Width, c.Height = o.CropW, o.CropH
	}
	m := image.NewNRGBA(image.Rect(0, 0, c.Width, c.Height))
	draw.Draw(m, m.Rect, src, image.Pt(o.CropX, o.CropY), draw.Src)
	if w == c.Width && h == c.Height && !o.Horizontal && !o.Vertical && !o.Grayscale && o.Rotate == 0 {
		return m, watermark(m, o)
	}
	rect := image.Rect(0, 0, w, h)
	if o.Rotate%180 != 0 {
		rect = image.Rect(0, 0, h, w)
	}
	dst := image.NewNRGBA(rect)
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			p := m.NRGBAAt(x, y)
			if w != c.Width || h != c.Height {
				p = sample(m, (float64(x)+.5)*float64(c.Width)/float64(w)-.5, (float64(y)+.5)*float64(c.Height)/float64(h)-.5)
			}
			if o.Grayscale {
				v := color.GrayModel.Convert(color.RGBA{p.R, p.G, p.B, 255}).(color.Gray).Y
				p.R, p.G, p.B = v, v, v
			}
			i, j := x, y
			if o.Horizontal {
				i = w - 1 - x
			}
			if o.Vertical {
				j = h - 1 - y
			}
			switch o.Rotate {
			case 90:
				i, j = h-1-j, i
			case 180:
				i, j = w-1-i, h-1-j
			case 270:
				i, j = j, w-1-i
			}
			dst.SetNRGBA(i, j, p)
		}
	}
	return dst, watermark(dst, o)
}

func sample(m *image.NRGBA, x, y float64) color.NRGBA {
	x, y = max(0, x), max(0, y)
	i, j := int(x), int(y)
	dx, dy := x-float64(i), y-float64(j)
	i += m.Rect.Min.X
	j += m.Rect.Min.Y
	var a, r, g, b float64
	for k, t := range [4]float64{(1 - dx) * (1 - dy), dx * (1 - dy), (1 - dx) * dy, dx * dy} {
		p := m.NRGBAAt(min(i+k%2, m.Rect.Max.X-1), min(j+k/2, m.Rect.Max.Y-1))
		v := float64(p.A) * t
		a += v
		r += float64(p.R) * v
		g += float64(p.G) * v
		b += float64(p.B) * v
	}
	if a < .5 {
		return color.NRGBA{}
	}
	return color.NRGBA{byte(math.Round(r / a)), byte(math.Round(g / a)), byte(math.Round(b / a)), byte(math.Round(a))}
}

func Encode(m *image.NRGBA, f string, q int) ([]byte, error) {
	if m == nil || !valid(m.Rect.Dx(), m.Rect.Dy()) {
		return nil, errors.New("invalid image dimensions")
	}
	if q < 1 || q > 100 {
		return nil, errors.New("quality must be 1–100")
	}
	var b bytes.Buffer
	var e error
	switch f {
	case "png":
		e = png.Encode(&b, m)
	case "gif":
		e = gif.Encode(&b, indexed(m), nil)
	case "jpeg":
		flat := image.NewRGBA(m.Rect)
		draw.Draw(flat, m.Rect, image.White, image.Point{}, draw.Src)
		draw.Draw(flat, m.Rect, m, m.Rect.Min, draw.Over)
		e = jpeg.Encode(&b, flat, &jpeg.Options{Quality: q})
	case "bmp":
		if m.Opaque() {
			return EncodeBMP(m, 24)
		}
		return EncodeBMP(m, 32)
	default:
		return nil, errors.New("unsupported output format")
	}
	return b.Bytes(), e
}

func DataURI(f string, b []byte) string {
	return "data:image/" + f + ";base64," + base64.StdEncoding.EncodeToString(b)
}

// GIF has one transparent index. A fixed RGB cube keeps quantization
// linear in the pixel count even for large photographs.
func indexed(m *image.NRGBA) *image.Paletted {
	palette := color.Palette{color.Transparent}
	for i := 0; i < 216; i++ {
		palette = append(palette, color.RGBA{byte(i / 36 * 51), byte(i / 6 % 6 * 51), byte(i % 6 * 51), 255})
	}
	out := image.NewPaletted(m.Rect, palette)
	level := func(v byte) int { return (int(v) + 25) / 51 }
	for y := m.Rect.Min.Y; y < m.Rect.Max.Y; y++ {
		for x := m.Rect.Min.X; x < m.Rect.Max.X; x++ {
			c := m.NRGBAAt(x, y)
			if c.A >= 128 {
				out.SetColorIndex(x, y, byte(1+36*level(c.R)+6*level(c.G)+level(c.B)))
			}
		}
	}
	return out
}
