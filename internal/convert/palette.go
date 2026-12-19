package convert

import (
	"archive/zip"
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"image"
	"image/png"
	"math"
	"sort"
	"strings"
)

type Swatch struct {
	Hex     string  `json:"hex"`
	RGB     string  `json:"rgb"`
	HSL     string  `json:"hsl"`
	Percent float64 `json:"percent"`
}
type PaletteResult struct {
	Colors []Swatch `json:"colors"`
	CSS    string   `json:"css"`
}

func hsl(r, g, b float64) string {
	r, g, b = r/255, g/255, b/255
	hi, lo := max(r, g, b), min(r, g, b)
	d, l := hi-lo, (hi+lo)/2
	var h, s float64
	if d != 0 {
		s = d / (1 - math.Abs(2*l-1))
		switch hi {
		case r:
			h = (g - b) / d
		case g:
			h = 2 + (b-r)/d
		case b:
			h = 4 + (r-g)/d
		}
	}
	return fmt.Sprintf("hsl(%d, %.0f%%, %.0f%%)", int(math.Round(h*60+360))%360, s*100, l*100)
}

// Palette ranks 4-bit RGB bins by opacity-weighted pixel count.
func Palette(m *image.NRGBA) (PaletteResult, error) {
	if m == nil || !valid(m.Rect.Dx(), m.Rect.Dy()) {
		return PaletteResult{}, errors.New("invalid image dimensions")
	}
	type bin struct{ weight, r, g, b int64 }
	bins := make([]bin, 4096)
	var total int64
	for y := m.Rect.Min.Y; y < m.Rect.Max.Y; y++ {
		for x := m.Rect.Min.X; x < m.Rect.Max.X; x++ {
			p := m.NRGBAAt(x, y)
			a := int64(p.A)
			v := &bins[int(p.R>>4)<<8|int(p.G>>4)<<4|int(p.B>>4)]
			v.weight += a
			total += a
			v.r += int64(p.R) * a
			v.g += int64(p.G) * a
			v.b += int64(p.B) * a
		}
	}
	if total == 0 {
		return PaletteResult{}, errors.New("image is transparent")
	}
	sort.SliceStable(bins, func(i, j int) bool { return bins[i].weight > bins[j].weight })
	var css strings.Builder
	css.WriteString(":root {\n")
	var out PaletteResult
	for i, v := range bins[:8] {
		n := v.weight
		if n == 0 {
			break
		}
		r, g, b := (v.r+n/2)/n, (v.g+n/2)/n, (v.b+n/2)/n
		hex := fmt.Sprintf("#%02X%02X%02X", r, g, b)
		out.Colors = append(out.Colors, Swatch{hex, fmt.Sprintf("rgb(%d, %d, %d)", r, g, b), hsl(float64(r), float64(g), float64(b)), math.Round(float64(n)*10000/float64(total)) / 100})
		fmt.Fprintf(&css, "  --color-%d: %s;\n", i+1, hex)
	}
	out.CSS = css.String() + "}"
	return out, nil
}

const iconLinks = `<link rel="icon" href="/favicon.ico" sizes="16x16 32x32">
<link rel="icon" type="image/png" sizes="16x16" href="/favicon-16x16.png">
<link rel="icon" type="image/png" sizes="32x32" href="/favicon-32x32.png">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">`
const manifest = `{"name":"Site","short_name":"Site","icons":[{"src":"icon-192.png","sizes":"192x192","type":"image/png"},{"src":"icon-512.png","sizes":"512x512","type":"image/png"}],"display":"standalone","start_url":"/"}`

func Favicon(m *image.NRGBA) ([]byte, error) {
	if m == nil || !valid(m.Rect.Dx(), m.Rect.Dy()) {
		return nil, errors.New("invalid image dimensions")
	}
	var buf, ico bytes.Buffer
	z := zip.NewWriter(&buf)
	add := func(name string, data []byte) error {
		w, e := z.Create(name)
		if e != nil {
			return e
		}
		_, e = w.Write(data)
		return e
	}
	ico.Write([]byte{0, 0, 1, 0, 2, 0})
	offset := uint32(6 + 2*16)
	var payload bytes.Buffer
	for i, size := range []int{16, 32, 180, 192, 512} {
		dst := image.NewNRGBA(image.Rect(0, 0, size, size))
		scale := float64(max(m.Rect.Dx(), m.Rect.Dy())) / float64(size)
		for y := 0; y < size; y++ {
			for x := 0; x < size; x++ {
				sx := (float64(x-size/2)+.5)*scale + float64(m.Rect.Dx())/2
				sy := (float64(y-size/2)+.5)*scale + float64(m.Rect.Dy())/2
				if sx >= 0 && sy >= 0 && sx < float64(m.Rect.Dx()) && sy < float64(m.Rect.Dy()) {
					dst.SetNRGBA(x, y, sample(m, sx-.5, sy-.5))
				}
			}
		}
		var data bytes.Buffer
		if e := png.Encode(&data, dst); e != nil {
			return nil, e
		}
		name := []string{"favicon-16x16.png", "favicon-32x32.png", "apple-touch-icon.png", "icon-192.png", "icon-512.png"}[i]
		if e := add(name, data.Bytes()); e != nil {
			return nil, e
		}
		if i < 2 {
			ico.Write([]byte{byte(size), byte(size), 0, 0, 1, 0, 32, 0})
			binary.Write(&ico, binary.LittleEndian, uint32(data.Len()))
			binary.Write(&ico, binary.LittleEndian, offset)
			offset += uint32(data.Len())
			payload.Write(data.Bytes())
		}
	}
	ico.Write(payload.Bytes())
	if e := add("favicon.ico", ico.Bytes()); e != nil {
		return nil, e
	}
	if e := add("site.webmanifest", []byte(manifest)); e != nil {
		return nil, e
	}
	if e := add("links.html", []byte(iconLinks)); e != nil {
		return nil, e
	}
	if e := z.Close(); e != nil {
		return nil, e
	}
	return buf.Bytes(), nil
}
