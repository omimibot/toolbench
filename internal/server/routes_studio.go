package server

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"

	"github.com/omimibot/toolbench/internal/convert"
	"github.com/omimibot/toolbench/internal/pdf"
	"github.com/omimibot/toolbench/internal/pin"
)

func registerStudio(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/pin/capabilities", func(w http.ResponseWriter, r *http.Request) { reply(w, 200, pin.Capabilities()) })
	slot := make(chan struct{}, 1)
	heavy := func(path string, limit int64, run http.HandlerFunc) {
		mux.HandleFunc("POST /api/"+path, func(w http.ResponseWriter, r *http.Request) {
			select {
			case slot <- struct{}{}:
				defer func() { <-slot }()
			default:
				fail(w, 429, "Studio is busy")
				return
			}
			r.Body = http.MaxBytesReader(w, r.Body, limit)
			run(w, r)
		})
	}
	for _, name := range []string{"palette", "favicon"} {
		heavy("convert/"+name, 22<<20, func(w http.ResponseWriter, r *http.Request) {
			var q struct{ Image []byte }
			if !studioJSON(w, r, &q) {
				return
			}
			m, e := convert.Decode(q.Image, convert.Options{})
			if e != nil {
				requestError(w, 400, e)
				return
			}
			if name == "palette" {
				result, e := convert.Palette(m)
				if e != nil {
					requestError(w, 400, e)
					return
				}
				reply(w, 200, result)
				return
			}
			b, e := convert.Favicon(m)
			if e != nil {
				requestError(w, 400, e)
				return
			}
			w.Header().Set("Content-Type", "application/zip")
			w.Header().Set("Content-Disposition", `attachment; filename="favicon.zip"`)
			w.Write(b)
		})
	}
	heavy("convert/gif", 90<<20, func(w http.ResponseWriter, r *http.Request) {
		var q struct {
			Frames imageList
			convert.GIFOptions
		}
		q.GIFOptions = convert.GIFOptions{Delay: 250, Width: 640, Height: 640}
		if !studioJSON(w, r, &q) {
			return
		}
		b, err := convert.AnimatedGIF(q.Frames, q.GIFOptions)
		if err != nil {
			requestError(w, 400, err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"data_url":"data:image/gif;base64,`)
		writeImageData(w, b)
	})
	heavy("convert/text-pdf", 2<<20, func(w http.ResponseWriter, r *http.Request) {
		q := pdf.Document{Margin: 48}
		if !studioJSON(w, r, &q) {
			return
		}
		b, err := pdf.TextPDF(q)
		if err != nil {
			requestError(w, 400, err)
			return
		}
		w.Header().Set("Content-Type", "application/pdf")
		w.Header().Set("Content-Disposition", `attachment; filename="document.pdf"`)
		w.Write(b)
	})
	heavy("convert/pdf-inspect", 44<<20, func(w http.ResponseWriter, r *http.Request) {
		var q struct {
			Path string
			Data []byte
		}
		if !studioJSON(w, r, &q) {
			return
		}
		if q.Path != "" {
			info, e := os.Stat(q.Path)
			if e != nil || !info.Mode().IsRegular() || info.Size() > pdf.MaxInspectBytes || q.Data != nil {
				fail(w, 400, "expected one regular PDF up to 32 MiB")
				return
			}
			f, e := os.Open(q.Path)
			if e != nil {
				requestError(w, 400, e)
				return
			}
			defer f.Close()
			q.Data, e = io.ReadAll(io.LimitReader(f, pdf.MaxInspectBytes+1))
			if e != nil {
				requestError(w, 400, e)
				return
			}
		}
		m, e := pdf.Inspect(q.Data)
		if e != nil {
			requestError(w, 400, e)
			return
		}
		reply(w, 200, m)
	})
	heavy("convert/pdf", 90<<20, func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Images imageList
			pdf.Options
		}
		if !studioJSON(w, r, &req) {
			return
		}
		b, e := pdf.Stitch(req.Images, req.Options)
		if e != nil {
			requestError(w, 400, e)
			return
		}
		w.Header().Set("Content-Type", "application/pdf")
		w.Header().Set("Content-Disposition", `attachment; filename="studio.pdf"`)
		w.Write(b)
	})
	for _, path := range []string{"convert/image", "pin/native"} {
		heavy(path, 22<<20, func(w http.ResponseWriter, r *http.Request) {
			var req struct {
				Image            []byte
				Format           string
				Quality, Opacity int
				Strip            bool `json:"strip_metadata"`
				convert.Options
			}
			req.Quality = 90
			req.Opacity = 100
			if !studioJSON(w, r, &req) {
				return
			}
			m, e := convert.Decode(req.Image, req.Options)
			if e != nil {
				requestError(w, 400, e)
				return
			}
			if path == "pin/native" {
				if e = pin.Launch(m, req.Opacity, "Toolbench"); e != nil {
					requestError(w, 400, e)
					return
				}
				reply(w, 200, map[string]bool{"started": true})
				return
			}
			b, e := convert.Encode(m, req.Format, req.Quality)
			if e != nil {
				requestError(w, 400, e)
				return
			}
			// Stream both fields to avoid buffering multiple copies of large exports.
			w.Header().Set("Content-Type", "application/json")
			fmt.Fprintf(w, `{"width":%d,"height":%d,"byte_delta":%d,"data_url":"data:image/%s;base64,`, m.Rect.Dx(), m.Rect.Dy(), len(b)-len(req.Image), req.Format)
			writeImageData(w, b)
		})
	}
}

func studioJSON[T any](w http.ResponseWriter, r *http.Request, v *T) bool {
	d := json.NewDecoder(r.Body)
	d.DisallowUnknownFields()
	if d.Decode(&v) != nil || v == nil || d.Decode(new(struct{})) != io.EOF {
		fail(w, 400, "invalid or oversized Studio request")
		return false
	}
	return true
}

// Bound the list during parsing as well as inside Stitch. Even an array
// containing millions of empty strings fits in the encoded request limit.
type imageList [][]byte

func (images *imageList) UnmarshalJSON(data []byte) error {
	d := json.NewDecoder(bytes.NewReader(data))
	start, err := d.Token()
	if err != nil || start != json.Delim('[') {
		return errors.New("expected image array")
	}
	total := 0
	for d.More() {
		if len(*images) >= 50 {
			return errors.New("too many images")
		}
		var image []byte
		if err := d.Decode(&image); err != nil {
			return err
		}
		total += len(image)
		if len(image) == 0 || len(image) > convert.MaxBytes || total > 64<<20 {
			return errors.New("invalid image size")
		}
		*images = append(*images, image)
	}
	_, err = d.Token()
	return err
}

func writeImageData(w http.ResponseWriter, b []byte) {
	for _, end := range []string{`","base64":"`, `"}`} {
		enc := base64.NewEncoder(base64.StdEncoding, w)
		if _, err := enc.Write(b); err != nil || enc.Close() != nil {
			return
		}
		io.WriteString(w, end)
	}
}
