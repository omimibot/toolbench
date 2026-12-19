package tools

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"unicode/utf8"
)

type ManifestRequest struct{ Path, Mode, Manifest string }

func manifestName(name string) bool {
	return fs.ValidPath(name) && name != "." && filepath.IsLocal(name) && !strings.ContainsAny(name, "\\:\r\n\x00") && utf8.ValidString(name)
}

func Manifest(q ManifestRequest) (M, error) {
	root, err := localDirectory(q.Path)
	if err != nil {
		return nil, err
	}
	const maxEntries = 5000
	var total int64
	buf := make([]byte, 32<<10)
	hash := func(path string, info fs.FileInfo) (string, error) {
		remaining := int64(1<<30) - total
		if info.Size() > remaining {
			return "", errors.New("manifest exceeds 1 GiB")
		}
		f, e := openChecked(path, info)
		if e != nil {
			return "", e
		}
		defer f.Close()
		h := sha256.New()
		n, e := io.CopyBuffer(h, io.LimitReader(f, info.Size()+1), buf)
		if e != nil {
			return "", e
		}
		if n != info.Size() {
			return "", errors.New("file changed during hashing")
		}
		total += n
		return hex.EncodeToString(h.Sum(nil)), nil
	}
	if q.Mode == "generate" {
		count, visited := 0, 0
		var out strings.Builder
		err = filepath.WalkDir(root, func(path string, d fs.DirEntry, e error) error {
			if e != nil {
				return e
			}
			visited++
			if visited > 100000 {
				return errors.New("too many directory entries")
			}
			if skip := skipReparse(d); skip != nil {
				return skip
			}
			if !d.Type().IsRegular() {
				return nil
			}
			rel, e := filepath.Rel(root, path)
			name := filepath.ToSlash(rel)
			if e != nil || !manifestName(name) {
				return errors.New("unsupported manifest filename")
			}
			if count >= maxEntries || out.Len()+67+len(name) > 2<<20 {
				return errors.New("manifest exceeds 5000 files or 2 MiB")
			}
			info, e := d.Info()
			if e != nil {
				return e
			}
			sum, e := hash(path, info)
			if e != nil {
				return e
			}
			out.WriteString(sum + "  " + name + "\n")
			count++
			return nil
		})
		if err != nil {
			return nil, err
		}
		return M{"manifest": out.String(), "files": count, "bytes": total}, nil
	}
	if q.Mode != "verify" {
		return nil, errors.New("choose generate or verify")
	}
	counts := map[string]int{"OK": 0, "MISMATCH": 0, "MISSING": 0, "UNSAFE": 0}
	results := []M{}
	for rest := q.Manifest; rest != ""; {
		var line string
		line, rest, _ = strings.Cut(rest, "\n")
		line = strings.TrimSuffix(line, "\r")
		if line == "" {
			continue
		}
		if len(results) >= maxEntries {
			return nil, errors.New("maximum 5000 entries")
		}
		if len(line) < 67 || line[64] != ' ' || (line[65] != ' ' && line[65] != '*') {
			return nil, errors.New("expected SHA256SUMS lines")
		}
		if _, e := hex.DecodeString(line[:64]); e != nil {
			return nil, errors.New("invalid SHA-256 digest")
		}
		name, status := line[66:], "UNSAFE"
		if manifestName(name) {
			path := root
			parts := strings.Split(name, "/")
			for i, part := range parts {
				path = filepath.Join(path, part)
				info, e := os.Lstat(path)
				if errors.Is(e, fs.ErrNotExist) {
					status = "MISSING"
					break
				}
				if e != nil || info.Mode()&fs.ModeSymlink != 0 || reparse(info) {
					break
				}
				if i < len(parts)-1 {
					if !info.IsDir() {
						break
					}
					continue
				}
				if !info.Mode().IsRegular() {
					break
				}
				sum, e := hash(path, info)
				if e != nil {
					return nil, e
				}
				status = "MISMATCH"
				if strings.EqualFold(sum, line[:64]) {
					status = "OK"
				}
			}
		}
		counts[status]++
		results = append(results, M{"file": name, "status": status})
	}
	if len(results) == 0 {
		return nil, errors.New("paste a SHA256SUMS manifest")
	}
	return M{"counts": counts, "results": results, "files": len(results), "bytes": total}, nil
}
