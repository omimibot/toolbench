package convert

import (
	"encoding/binary"
	"errors"
	"image"
	"image/color"
	"io"
)

// BITMAPINFOHEADER only. BI_RGB rows are DWORD aligned, BGR or BGRA.
// We use the fourth byte as straight alpha (some readers ignore it).
var invalidBMP = errors.New("invalid or unsupported BMP")
var le = binary.LittleEndian

type header struct {
	w, h, step, stride, offset int
	top                        bool
}

func parse(r io.Reader) (header, error) {
	var b [54]byte
	var p header
	if _, e := io.ReadFull(r, b[:]); e != nil || string(b[:2]) != "BM" || le.Uint32(b[14:]) != 40 || le.Uint16(b[26:]) != 1 || le.Uint32(b[30:]) != 0 {
		return p, invalidBMP
	}
	bits := le.Uint16(b[28:])
	if bits != 24 && bits != 32 {
		return p, invalidBMP
	}
	p.w = int(int32(le.Uint32(b[18:])))
	p.h = int(int32(le.Uint32(b[22:])))
	if p.h < 0 {
		p.top = true
		p.h = -p.h
	}
	if !valid(p.w, p.h) {
		return p, invalidBMP
	}
	p.step = int(bits / 8)
	p.stride = (p.w*p.step + 3) &^ 3
	p.offset = int(le.Uint32(b[10:]))
	size := p.h * p.stride
	if n := le.Uint32(b[34:]); p.offset < 54 || p.offset > MaxBytes-size || int(le.Uint32(b[2:])) != p.offset+size || n != 0 && int(n) != size {
		return p, invalidBMP
	}
	return p, nil
}

func init() {
	image.RegisterFormat("bmp", "BM", readBMP, func(r io.Reader) (image.Config, error) {
		p, e := parse(r)
		return image.Config{ColorModel: color.NRGBAModel, Width: p.w, Height: p.h}, e
	})
}

func readBMP(r io.Reader) (image.Image, error) {
	p, e := parse(r)
	if e != nil {
		return nil, e
	}
	if _, e = io.CopyN(io.Discard, r, int64(p.offset-54)); e != nil {
		return nil, e
	}
	m := image.NewNRGBA(image.Rect(0, 0, p.w, p.h))
	row := make([]byte, p.stride)
	for i := 0; i < p.h; i++ {
		if _, e = io.ReadFull(r, row); e != nil {
			return nil, e
		}
		y := p.h - 1 - i
		if p.top {
			y = i
		}
		for x := 0; x < p.w; x++ {
			j := x * p.step
			a := byte(255)
			if p.step == 4 {
				a = row[j+3]
			}
			m.SetNRGBA(x, y, color.NRGBA{row[j+2], row[j+1], row[j], a})
		}
	}
	return m, nil
}

func EncodeBMP(m *image.NRGBA, bits int) ([]byte, error) {
	if m == nil {
		return nil, invalidBMP
	}
	w, h := m.Rect.Dx(), m.Rect.Dy()
	if !valid(w, h) || bits != 24 && bits != 32 {
		return nil, invalidBMP
	}
	step := bits / 8
	stride := (w*step + 3) &^ 3
	b := make([]byte, 54+h*stride)
	copy(b, "BM")
	for i, v := range map[int]int{2: len(b), 10: 54, 14: 40, 18: w, 22: h, 34: h * stride} {
		le.PutUint32(b[i:], uint32(v))
	}
	le.PutUint16(b[26:], 1)
	le.PutUint16(b[28:], uint16(bits))
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			c := m.NRGBAAt(x+m.Rect.Min.X, y+m.Rect.Min.Y)
			i := 54 + (h-1-y)*stride + x*step
			b[i], b[i+1], b[i+2] = c.B, c.G, c.R
			if step == 4 {
				b[i+3] = c.A
			}
		}
	}
	return b, nil
}
