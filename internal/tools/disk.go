package tools

import (
	"crypto/sha256"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

type item struct {
	Path  string
	Bytes int64
}

func top(m map[string]int64) []item {
	a := []item{}
	for p, n := range m {
		a = append(a, item{p, n})
	}
	sort.Slice(a, func(i, j int) bool { return a[i].Bytes > a[j].Bytes })
	return a[:min(len(a), 20)]
}

func Disk(r Request) (M, error)       { return walk(r, false) }
func Duplicates(r Request) (M, error) { return walk(r, true) }
func walk(r Request, dups bool) (M, error) {
	root := filepath.Clean(r.Path)
	s, e := os.Lstat(root)
	if r.Path == "" || e != nil || !s.IsDir() {
		return nil, errors.New("choose a directory")
	}
	// Keep only the largest files, even when walking millions of entries.
	files := make([]item, 0, 20)
	dirs, ext := map[string]int64{}, map[string]int64{}
	sizes := map[int64][]string{}
	skipped := 0
	var total int64
	e = filepath.WalkDir(root, func(p string, d fs.DirEntry, e error) error {
		if e != nil {
			if p == root {
				return e
			}
			skipped++
			return nil
		}
		if !d.Type().IsRegular() {
			return nil
		}
		info, e := d.Info()
		if e != nil {
			skipped++
			return nil
		}
		n := info.Size()
		total += n
		if dups {
			sizes[n] = append(sizes[n], p)
			return nil
		}
		if len(files) < 20 || n > files[19].Bytes {
			i := sort.Search(len(files), func(i int) bool { return files[i].Bytes < n })
			if len(files) < 20 {
				files = append(files, item{})
			}
			copy(files[i+1:], files[i:])
			files[i] = item{p, n}
		}
		k := strings.ToLower(filepath.Ext(p))
		if k == "" {
			k = "(none)"
		}
		ext[k] += n
		for dir := filepath.Dir(p); dir != root && dir != filepath.Dir(dir); dir = filepath.Dir(dir) {
			dirs[dir] += n
		}
		return nil
	})
	if e != nil {
		return nil, e
	}
	if !dups {
		return M{"bytes": total, "files": files, "directories": top(dirs), "extensions": top(ext), "skipped": skipped}, nil
	}
	groups := []M{}
	buf := make([]byte, 32<<10)
	var savings int64
	for n, paths := range sizes {
		buckets := [][]string{paths}
		for _, partial := range []bool{true, false} {
			var next [][]string
			for _, bucket := range buckets {
				if len(bucket) < 2 {
					continue
				}
				byHash := map[string][]string{}
				for _, p := range bucket {
					f, e := os.Open(p)
					if e != nil {
						skipped++
						continue
					}
					var src io.Reader = f
					if partial {
						src = io.LimitReader(f, 4096)
					}
					h := sha256.New()
					_, e = io.CopyBuffer(h, struct{ io.Reader }{src}, buf)
					f.Close()
					if e != nil {
						skipped++
						continue
					}
					k := string(h.Sum(nil))
					byHash[k] = append(byHash[k], p)
				}
				for _, g := range byHash {
					if len(g) > 1 {
						next = append(next, g)
					}
				}
			}
			buckets = next
		}
		for _, g := range buckets {
			save := int64(len(g)-1) * n
			savings += save
			groups = append(groups, M{"keep": g[0], "duplicates": g[1:], "bytes": save})
		}
	}
	return M{"dry_run": true, "groups": groups, "potential_bytes": savings, "skipped": skipped}, nil
}
