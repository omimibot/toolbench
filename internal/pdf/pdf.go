// Package pdf writes deterministic, single-image pages without external tools.
package pdf

import (
	"bytes"
	"compress/zlib"
	"errors"
	"fmt"
	"image/color"
	"math"

	"github.com/omimibot/toolbench/internal/convert"
)

type Options struct {
	Page          string `json:"page_size"`
	Orientation   string
	Margin        int    `json:"margin_pt"`
	Fit           string `json:"fit_mode"`
	Strip         bool   `json:"strip_metadata"`
	Quality       *int
	Width, Height int
}

// count tracks binary as well as textual writes.
type writer struct {
	buf     bytes.Buffer
	count   int
	offsets []int
}

func (w *writer) Write(p []byte) (int, error) { n, e := w.buf.Write(p); w.count += n; return n, e }
func (w *writer) print(s string, a ...any)    { fmt.Fprintf(w, s, a...) }
func (w *writer) obj(n int)                   { w.offsets[n] = w.count; w.print("%d 0 obj\n", n) }
func (w *writer) stream(n int, attrs string, b []byte) {
	w.obj(n)
	w.print("<< %s /Length %d >>\nstream\n", attrs, len(b))
	w.Write(b)
	w.print("\nendstream\nendobj\n")
}

func compress(b []byte) []byte {
	var out bytes.Buffer
	z := zlib.NewWriter(&out)
	z.Write(b)
	z.Close()
	return out.Bytes()
}

func Stitch(images [][]byte, o Options) ([]byte, error) {
	if len(images) < 1 || len(images) > 50 {
		return nil, errors.New("select 1–50 images")
	}
	if o.Margin < 0 || o.Margin > 72 || o.Quality != nil && (*o.Quality < 1 || *o.Quality > 100) ||
		o.Page != "" && o.Page != "auto" && o.Page != "letter" && o.Page != "a4" ||
		o.Orientation != "" && o.Orientation != "auto" && o.Orientation != "portrait" && o.Orientation != "landscape" ||
		o.Fit != "" && o.Fit != "contain" && o.Fit != "fill" {
		return nil, errors.New("invalid PDF options")
	}
	resize := convert.Options{Width: o.Width, Height: o.Height, Preserve: true}
	var budget convert.Budget
	for _, b := range images {
		if e := budget.Reserve(b, resize); e != nil {
			return nil, e
		}
	}
	w := writer{offsets: make([]int, 3+len(images))}
	w.print("%%PDF-1.4\n%%\xe2\xe3\xcf\xd3\n")
	w.obj(1)
	w.print("<< /Type /Catalog /Pages 2 0 R >>\nendobj\n")
	w.obj(2)
	w.print("<< /Type /Pages /Count %d /Kids [", len(images))
	for i := range images {
		w.print("%d 0 R ", 3+i)
	}
	w.print("] >>\nendobj\n")
	for i, b := range images {
		if e := w.page(i+3, b, o, resize); e != nil {
			return nil, e
		}
	}
	return w.finish(), nil
}
func (w *writer) finish() []byte {
	start := w.count
	w.print("xref\n0 %d\n0000000000 65535 f \n", len(w.offsets))
	for _, off := range w.offsets[1:] {
		w.print("%010d 00000 n \n", off)
	}
	w.print("trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(w.offsets), start)
	return w.buf.Bytes()
}

func (w *writer) next() int { w.offsets = append(w.offsets, 0); return len(w.offsets) - 1 }
func (w *writer) page(id int, b []byte, o Options, resize convert.Options) error {
	m, e := convert.Decode(b, resize)
	if e != nil {
		return e
	}
	c, f, _ := convert.Inspect(b)
	x, y := m.Rect.Dx(), m.Rect.Dy()
	attrs := fmt.Sprintf("/Type /XObject /Subtype /Image /Width %d /Height %d /BitsPerComponent 8", x, y)
	space, filter := "RGB", "FlateDecode"
	if f == "jpeg" {
		filter = "DCTDecode"
		if o.Strip || o.Quality != nil || o.Width != 0 || o.Height != 0 || c.ColorModel == color.CMYKModel {
			q := 90
			if o.Quality != nil {
				q = *o.Quality
			}
			b, e = convert.Encode(m, "jpeg", q)
			if e != nil {
				return e
			}
		} else if c.ColorModel == color.GrayModel {
			space = "Gray"
		}
	} else {
		rgb := make([]byte, 0, x*y*3)
		var alpha []byte
		if !m.Opaque() {
			alpha = make([]byte, 0, x*y)
		}
		for p := m.Pix; len(p) > 0; p = p[4:] {
			rgb = append(rgb, p[:3]...)
			if alpha != nil {
				alpha = append(alpha, p[3])
			}
		}
		if alpha != nil {
			n := w.next()
			w.stream(n, attrs+" /ColorSpace /DeviceGray /Filter /FlateDecode", compress(alpha))
			attrs += fmt.Sprintf(" /SMask %d 0 R", n)
		}
		b = compress(rgb)
	}
	img := w.next()
	w.stream(img, attrs+" /ColorSpace /Device"+space+" /Filter /"+filter, b)
	margin := float64(o.Margin)
	a, h := float64(x), float64(y)
	pw, ph := a+2*margin, h+2*margin
	switch o.Page {
	case "a4":
		pw, ph = 595.28, 841.89
	case "letter":
		pw, ph = 612, 792
	}
	landscape := o.Orientation == "landscape" || o.Orientation != "portrait" && x > y
	if landscape != (pw > ph) {
		pw, ph = ph, pw
	}
	cw, ch := pw-2*margin, ph-2*margin
	scale := math.Min(cw/a, ch/h)
	if o.Fit == "fill" {
		scale = math.Max(cw/a, ch/h)
	}
	a *= scale
	h *= scale
	content := w.next()
	w.stream(content, "", []byte(fmt.Sprintf("q %f %f %f %f re W n %f 0 0 %f %f %f cm /Im Do Q", margin, margin, cw, ch, a, h, (pw-a)/2, (ph-h)/2)))
	w.obj(id)
	w.print("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %f %f] /Resources << /XObject << /Im %d 0 R >> >> /Contents %d 0 R >>\nendobj\n", pw, ph, img, content)
	return nil
}
