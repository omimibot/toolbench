package lanshare

import (
	"archive/zip"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"unicode"
	"unicode/utf8"
)

type entry struct {
	path, name string
	info       fs.FileInfo
}

type item struct {
	File
	entries []entry
}

var unsafePath = errors.New("unsafe or changed file path")

func safeName(n string) bool {
	if n == "" || len(n) > 255 || !utf8.ValidString(n) || strings.ContainsAny(n, `/\:<>"|?*`) || strings.TrimRight(n, ". ") != n || strings.IndexFunc(n, unicode.IsControl) >= 0 {
		return false
	}
	base, _, _ := strings.Cut(strings.ToUpper(n), ".")
	base = strings.TrimRight(base, " ")
	switch base {
	case "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$":
		return false
	}
	if strings.HasPrefix(base, "COM") || strings.HasPrefix(base, "LPT") {
		suffix := base[3:]
		if utf8.RuneCountInString(suffix) == 1 && strings.Contains("123456789¹²³", suffix) {
			return false
		}
	}
	return true
}

func checkPath(p string) error {
	for {
		i, e := os.Lstat(p)
		if e != nil {
			return e
		}
		if i.Mode()&os.ModeSymlink != 0 || reparse(i) {
			return unsafePath
		}
		parent := filepath.Dir(p)
		if parent == p {
			return nil
		}
		p = parent
	}
}

func snapshot(p string) (item, error) {
	var f item
	if !filepath.IsAbs(p) || filepath.Clean(p) != p || !safeName(filepath.Base(p)) {
		return f, unsafePath
	}
	if e := checkPath(p); e != nil {
		return f, e
	}
	f.ID = random(16)
	f.Name = filepath.Base(p)
	err := filepath.WalkDir(p, func(path string, d fs.DirEntry, e error) error {
		if e != nil {
			return e
		}
		i, e := d.Info()
		if e != nil {
			return e
		}
		if !safeName(d.Name()) || reparse(i) || (!i.IsDir() && !i.Mode().IsRegular()) {
			return unsafePath
		}
		if path == p {
			f.Folder = i.IsDir()
		}
		rel, e := filepath.Rel(p, path)
		if e != nil || !filepath.IsLocal(rel) {
			return unsafePath
		}
		if i.IsDir() {
			if path == p {
				return nil
			}
			rel += "/"
		} else {
			// Windows directory entries may resolve identity lazily. Capture it
			// from an open handle while building the snapshot.
			if runtime.GOOS == "windows" {
				src, err := os.Open(path)
				if err != nil {
					return err
				}
				i, err = src.Stat()
				src.Close()
				if err != nil || !i.Mode().IsRegular() {
					return unsafePath
				}
			}
			f.Bytes += i.Size()
		}
		f.entries = append(f.entries, entry{path, filepath.ToSlash(rel), i})
		return nil
	})
	return f, err
}

func (e entry) open() (*os.File, error) {
	if err := checkPath(e.path); err != nil {
		return nil, err
	}
	f, err := os.Open(e.path)
	if err != nil {
		return nil, err
	}
	i, err := f.Stat()
	if err != nil || !i.Mode().IsRegular() || !os.SameFile(i, e.info) || i.Size() != e.info.Size() || !i.ModTime().Equal(e.info.ModTime()) {
		f.Close()
		return nil, unsafePath
	}
	return f, nil
}

func (f item) archive(w io.Writer) error {
	z := zip.NewWriter(w)
	for _, e := range f.entries {
		dst, err := z.CreateHeader(&zip.FileHeader{Name: e.name, Method: zip.Store, Modified: e.info.ModTime()})
		if err != nil {
			return err
		}
		if e.info.IsDir() {
			continue
		}
		src, err := e.open()
		if err != nil {
			return err
		}
		_, err = io.CopyN(dst, src, e.info.Size())
		src.Close()
		if err != nil {
			return err
		}
	}
	return z.Close()
}

// CreateTemp uses exclusive creation. Publish the generated name only after close.
func save(dir string, r io.Reader) (string, int64, error) {
	if err := checkPath(dir); err != nil {
		return "", 0, err
	}
	f, err := os.CreateTemp(dir, random(16)+"-")
	if err != nil {
		return "", 0, err
	}
	n, err := io.Copy(f, r)
	if closeErr := f.Close(); err == nil {
		err = closeErr
	}
	if err != nil {
		os.Remove(f.Name())
		return "", n, err
	}
	return f.Name(), n, nil
}
