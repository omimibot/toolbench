// Package pin stages sanitized images for local desktop helpers.
package pin

import (
	"errors"
	"image"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/omimibot/toolbench/internal/convert"
)

type Status struct {
	Native  bool   `json:"native"`
	Message string `json:"message"`
}

var invalid = errors.New("invalid controlled pin path or opacity")

func Window(path string, opacity int, title string) error {
	dir := filepath.Dir(path)
	if opacity < 20 || opacity > 100 || filepath.Dir(dir) != filepath.Clean(os.TempDir()) || !strings.HasPrefix(filepath.Base(dir), "toolbench-pin-") || path != filepath.Join(dir, "image.png") {
		return invalid
	}
	d, e := os.Lstat(dir)
	if e != nil || !d.IsDir() {
		return invalid
	}
	f, e := os.Lstat(path)
	if e != nil || !f.Mode().IsRegular() || f.Size() > convert.MaxBytes {
		return invalid
	}
	src, e := os.Open(path)
	if e != nil {
		return e
	}
	defer src.Close()
	if st, e := src.Stat(); e != nil || !os.SameFile(st, f) {
		return invalid
	}
	data, e := io.ReadAll(io.LimitReader(src, convert.MaxBytes+1))
	if e != nil {
		return e
	}
	if _, format, e := convert.Inspect(data); e != nil || format != "png" {
		return invalid
	}
	return show(path, data, opacity, title)
}

func Launch(m *image.NRGBA, opacity int, title string) error {
	if opacity < 20 || opacity > 100 {
		return invalid
	}
	s := Capabilities()
	if !s.Native {
		return errors.New(s.Message)
	}
	exe, e := os.Executable()
	if e != nil {
		return e
	}
	return stage(m, func(path string) *exec.Cmd { return command(exe, path, opacity, title) })
}

func stage(m *image.NRGBA, build func(string) *exec.Cmd) error {
	b, e := convert.Encode(m, "png", 100)
	if e != nil {
		return e
	}
	if len(b) > convert.MaxBytes {
		return errors.New("pin PNG exceeds 16 MiB")
	}
	dir, e := os.MkdirTemp("", "toolbench-pin-")
	if e != nil {
		return e
	}
	path := filepath.Join(dir, "image.png")
	cleanup := func() { os.Remove(path); os.Remove(dir) }
	if e = os.WriteFile(path, b, 0600); e != nil {
		cleanup()
		return e
	}
	cmd := build(path)
	if e = cmd.Start(); e != nil {
		cleanup()
		return e
	}
	go func() { cmd.Wait(); cleanup() }()
	return nil
}

// DIB returns top-down BGRX composited over white.
func DIB(m *image.NRGBA) []byte {
	if m == nil || m.Rect.Empty() {
		return nil
	}
	b := make([]byte, 0, m.Rect.Dx()*m.Rect.Dy()*4)
	for y := m.Rect.Min.Y; y < m.Rect.Max.Y; y++ {
		for x := m.Rect.Min.X; x < m.Rect.Max.X; x++ {
			c := m.NRGBAAt(x, y)
			over := func(v byte) byte { return byte(255 - ((255-int(v))*int(c.A)+127)/255) }
			b = append(b, over(c.B), over(c.G), over(c.R), 0)
		}
	}
	return b
}
