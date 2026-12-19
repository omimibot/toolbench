package tools

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
)

type SearchRequest struct {
	Path, Query, Glob string
	Regex             bool
	CaseInsensitive   bool  `json:"case_insensitive"`
	SkipHidden        *bool `json:"skip_hidden"`
	MaxFiles          int   `json:"max_files"`
	MaxFileBytes      int64 `json:"max_file_bytes"`
	MaxMatches        int   `json:"max_matches"`
}

func localDirectory(path string) (string, error) {
	root, err := filepath.Abs(path)
	if strings.TrimSpace(path) == "" || err != nil || checkDirectory(root) != nil {
		return "", errors.New("choose a directory without symlinks")
	}
	return root, nil
}

// Check the opened file still matches the regular file inspected during traversal.
func openChecked(path string, info fs.FileInfo) (*os.File, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	current, err := f.Stat()
	if err != nil || !current.Mode().IsRegular() || !os.SameFile(info, current) {
		f.Close()
		return nil, errors.New("file changed during scan")
	}
	return f, nil
}

func skipReparse(d fs.DirEntry) error {
	if runtime.GOOS == "windows" && d.IsDir() {
		if info, e := d.Info(); e != nil || reparse(info) {
			return fs.SkipDir
		}
	}
	return nil
}
func Search(q SearchRequest) (M, error) {
	root, err := localDirectory(q.Path)
	if err != nil {
		return nil, err
	}
	if q.Query == "" || len(q.Query) > 4096 {
		return nil, errors.New("enter a query of 1–4096 bytes")
	}
	if _, err = filepath.Match(q.Glob, ""); err != nil {
		return nil, err
	}
	pattern := q.Query
	if !q.Regex {
		pattern = regexp.QuoteMeta(pattern)
	}
	if q.CaseInsensitive {
		pattern = "(?i)" + pattern
	}
	re, err := regexp.Compile(pattern)
	if err != nil {
		return nil, err
	}
	if q.MaxFiles <= 0 || q.MaxFiles > 5000 {
		q.MaxFiles = 5000
	}
	if q.MaxFileBytes <= 0 || q.MaxFileBytes > 4<<20 {
		q.MaxFileBytes = 4 << 20
	}
	if q.MaxMatches <= 0 || q.MaxMatches > 500 {
		q.MaxMatches = 500
	}
	matches := []M{}
	scanned, visited, candidates := 0, 0, 0
	var buffer []byte
	truncated := false
	err = filepath.WalkDir(root, func(path string, d fs.DirEntry, e error) error {
		if e != nil {
			if path == root {
				return e
			}
			truncated = true
			return nil
		}
		if path == root {
			if d.Name() == ".git" || d.Name() == "node_modules" {
				return fs.SkipDir
			}
			return nil
		}
		visited++
		if visited > 100000 {
			truncated = true
			return fs.SkipAll
		}
		name := d.Name()
		if name == ".git" || name == "node_modules" || ((q.SkipHidden == nil || *q.SkipHidden) && strings.HasPrefix(name, ".")) {
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		}
		if skip := skipReparse(d); skip != nil {
			return skip
		}
		if !d.Type().IsRegular() {
			return nil
		}
		if q.Glob != "" {
			if ok, _ := filepath.Match(q.Glob, name); !ok {
				return nil
			}
		}
		if candidates >= q.MaxFiles {
			truncated = true
			return fs.SkipAll
		}
		candidates++
		info, e := d.Info()
		if e != nil || reparse(info) || info.Size() > q.MaxFileBytes {
			truncated = true
			return nil
		}
		f, e := openChecked(path, info)
		if e != nil {
			truncated = true
			return nil
		}
		defer f.Close()
		// Reuse storage and reject binaries before reading the rest of the file.
		if int64(cap(buffer)) < info.Size() {
			buffer = make([]byte, info.Size())
		}
		data := buffer[:info.Size()]
		prefix := data[:min(len(data), 4096)]
		if _, e = io.ReadFull(f, prefix); e != nil {
			truncated = true
			return nil
		}
		if bytes.IndexByte(prefix, 0) >= 0 {
			return nil
		}
		if _, e = io.ReadFull(f, data[len(prefix):]); e != nil {
			truncated = true
			return nil
		}
		scanned++
		rel, _ := filepath.Rel(root, path)
		for n := 1; len(data) > 0; n++ {
			var line []byte
			line, data, _ = bytes.Cut(data, []byte{'\n'})
			line = bytes.TrimSuffix(line, []byte{'\r'})
			for _, pair := range re.FindAllIndex(line, q.MaxMatches-len(matches)+1) {
				if len(matches) == q.MaxMatches {
					truncated = true
					return fs.SkipAll
				}
				start := max(0, pair[0]-80)
				matches = append(matches, M{"file": filepath.ToSlash(rel), "line": n, "column": pair[0] + 1, "snippet": string(line[start:min(len(line), start+320)])})
			}
		}
		return nil
	})
	return M{"matches": matches, "files_scanned": scanned, "truncated": truncated}, err
}
