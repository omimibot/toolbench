package tools

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"strings"
	"sync"
	"unicode"
	"unicode/utf8"
)

type RenameRequest struct {
	Path, Find, Replace, Template, Case, Preview string
	Regex, Recursive                             bool
	IncludeDirs                                  bool `json:"include_dirs"`
}
type change struct {
	Before   string `json:"before"`
	After    string `json:"after"`
	Conflict string `json:"conflict,omitempty"`
	Dir      bool   `json:"dir"`
	Size     int64  `json:"size"`
	Modified int64  `json:"modified"`
}
type batch struct {
	Root  string   `json:"root"`
	Rows  []change `json:"rows"`
	Ready bool     `json:"ready"`
}
type Renamer struct {
	mu      sync.Mutex
	Journal string
	pending batch
	request RenameRequest
	token   string
}

func nonce() (string, error) {
	var b [16]byte
	_, e := rand.Read(b[:])
	return hex.EncodeToString(b[:]), e
}
func safeRoot(root string) error {
	if !filepath.IsAbs(root) || filepath.Dir(root) == root {
		return errors.New("choose an absolute non-root directory")
	}
	return checkDirectory(root)
}
func checkDirectory(root string) error {
	for p := root; ; p = filepath.Dir(p) {
		s, e := os.Lstat(p)
		if e != nil {
			return e
		}
		if !s.IsDir() || s.Mode()&os.ModeSymlink != 0 || reparse(s) {
			return errors.New("expected a directory without symlinks")
		}
		if filepath.Dir(p) == p {
			return nil
		}
	}
}
func validName(name string) bool {
	return name != "" && len(name) <= 255 && utf8.ValidString(name) && filepath.IsLocal(name) && !strings.ContainsAny(name, `/\:*?"<>|`) && !strings.HasSuffix(name, ".") && !strings.HasSuffix(name, " ") && strings.IndexFunc(name, unicode.IsControl) < 0
}

var placeholder = regexp.MustCompile(`\{(name|ext|n|n:03)\}`)

func (q RenameRequest) transform() (func(string, int, bool) string, error) {
	var re *regexp.Regexp
	if q.Regex {
		var e error
		re, e = regexp.Compile(q.Find)
		if e != nil {
			return nil, e
		}
	}
	if q.Case != "" && q.Case != "none" && q.Case != "lower" && q.Case != "upper" && q.Case != "title" {
		return nil, errors.New("invalid case transform")
	}
	if len(q.Find)+len(q.Replace)+len(q.Template) > 1024 {
		return nil, errors.New("rename rule too long")
	}
	return func(s string, i int, dir bool) string {
		if q.Find != "" {
			if re != nil {
				s = re.ReplaceAllString(s, q.Replace)
			} else {
				s = strings.ReplaceAll(s, q.Find, q.Replace)
			}
		}
		if q.Template != "" {
			ext := filepath.Ext(s)
			if dir || ext == s {
				ext = ""
			}
			s = placeholder.ReplaceAllStringFunc(q.Template, func(t string) string {
				switch t {
				case "{name}":
					return strings.TrimSuffix(s, ext)
				case "{ext}":
					return ext
				case "{n:03}":
					return fmt.Sprintf("%03d", i)
				}
				return fmt.Sprint(i)
			})
		}
		switch q.Case {
		case "lower":
			return strings.ToLower(s)
		case "upper":
			return strings.ToUpper(s)
		case "title":
			return strings.Title(strings.ToLower(s))
		}
		return s
	}, nil
}
func plan(q RenameRequest, journal string) (batch, error) {
	b := batch{Root: filepath.Clean(q.Path), Rows: []change{}}
	if e := safeRoot(b.Root); e != nil {
		return b, e
	}
	transform, e := q.transform()
	if e != nil {
		return b, e
	}
	parents := map[string]string{".": "."}
	count := 0
	changed := false
	conflict := false
	var walk func(string) error
	walk = func(rel string) error {
		dir := filepath.Join(b.Root, rel)
		if e := safeRoot(dir); e != nil {
			return e
		}
		entries, e := os.ReadDir(dir)
		if e != nil {
			return e
		}
		count += len(entries)
		if count > 10000 {
			return errors.New("limit of 10000 entries exceeded")
		}
		targets := map[string][]int{}
		for _, entry := range entries {
			name := entry.Name()
			before := filepath.Join(rel, name)
			// On Windows, entry.Info can return stale directory timestamps
			// from enumeration. Read the path directly, as undo does.
			s, e := os.Lstat(filepath.Join(dir, name))
			if e != nil {
				return e
			}
			if s.IsDir() != entry.IsDir() {
				return fmt.Errorf("entry type changed: %s", before)
			}
			if !validName(name) || s.Mode()&os.ModeSymlink != 0 || reparse(s) || !s.IsDir() && !s.Mode().IsRegular() {
				return fmt.Errorf("unsafe entry or symlink: %s", before)
			}
			next := name
			eligible := !s.IsDir() || q.IncludeDirs
			if eligible {
				next = transform(name, len(b.Rows)+1, s.IsDir())
			}
			key := strings.ToLower(next)
			if !eligible {
				targets[key] = append(targets[key], -1)
				parents[before] = filepath.Join(parents[rel], name)
				continue
			}
			if len(next) > 1024 {
				return errors.New("generated filename too long")
			}
			row := change{Before: before, After: filepath.Join(parents[rel], next), Dir: s.IsDir(), Size: s.Size(), Modified: s.ModTime().UnixNano()}
			if s.IsDir() {
				parents[before] = row.After
			}
			if !validName(next) {
				row.Conflict = "Invalid filename"
				conflict = true
			}
			for _, p := range []string{before, row.After} {
				abs := filepath.Join(b.Root, p)
				if strings.EqualFold(abs, journal) || s.IsDir() && strings.HasPrefix(strings.ToLower(journal), strings.ToLower(abs+string(filepath.Separator))) {
					return errors.New("undo journal must be outside renamed entries")
				}
			}
			targets[key] = append(targets[key], len(b.Rows))
			b.Rows = append(b.Rows, row)
			changed = changed || next != name
		}
		for _, ids := range targets {
			if len(ids) > 1 {
				for _, id := range ids {
					if id >= 0 {
						b.Rows[id].Conflict = "Destination collision"
						conflict = true
					}
				}
			}
		}
		if q.Recursive {
			for _, entry := range entries {
				if entry.IsDir() {
					if e := walk(filepath.Join(rel, entry.Name())); e != nil {
						return e
					}
				}
			}
		}
		return nil
	}
	e = walk(".")
	b.Ready = changed && !conflict
	return b, e
}

type move struct{ from, to string }

func safeRelative(p string) bool {
	if !filepath.IsLocal(p) || filepath.Clean(p) != p {
		return false
	}
	for _, part := range strings.Split(p, string(filepath.Separator)) {
		if !validName(part) {
			return false
		}
	}
	return true
}
func moveFree(m move) error {
	if e := safeRoot(filepath.Dir(m.from)); e != nil {
		return e
	}
	if s, e := os.Lstat(m.from); e != nil {
		return e
	} else if s.Mode()&os.ModeSymlink != 0 || reparse(s) {
		return errors.New("symlink rejected")
	}
	if _, e := os.Lstat(m.to); !os.IsNotExist(e) {
		return fmt.Errorf("destination unavailable: %s", m.to)
	}
	return os.Rename(m.from, m.to)
}

// Stage siblings together. Children move before parents, and undo reverses that order.
func (b batch) execute(undo bool, commit func() error) (err error) {
	var done []move
	defer func() {
		if err != nil {
			for i := len(done) - 1; i >= 0; i-- {
				m := done[i]
				if e := moveFree(move{m.to, m.from}); e != nil {
					err = errors.Join(err, fmt.Errorf("rollback %s: %w", m.to, e))
				}
			}
		}
	}()
	groups := [][]move{}
	last := ""
	for _, r := range b.Rows {
		if !safeRelative(r.Before) || !safeRelative(r.After) {
			return errors.New("unsafe journal path")
		}
		from := filepath.Join(b.Root, r.Before)
		dir := filepath.Dir(from)
		to := filepath.Join(dir, filepath.Base(r.After))
		if from == to {
			continue
		}
		if undo {
			from, to = to, from
		}
		if last != dir {
			groups = append(groups, nil)
			last = dir
		}
		groups[len(groups)-1] = append(groups[len(groups)-1], move{from, to})
	}
	for i := range groups {
		g := groups[i]
		if !undo {
			g = groups[len(groups)-1-i]
		}
		var finish []move
		for _, m := range g {
			id, e := nonce()
			if e != nil {
				return e
			}
			tmp := filepath.Join(filepath.Dir(m.from), ".toolbench-"+id)
			start := move{m.from, tmp}
			if e = moveFree(start); e != nil {
				return e
			}
			done = append(done, start)
			finish = append(finish, move{tmp, m.to})
		}
		for _, m := range finish {
			if e := moveFree(m); e != nil {
				return e
			}
			done = append(done, m)
		}
	}
	return commit()
}
func saveBatch(path string, b batch) error {
	dir := filepath.Dir(path)
	if e := os.MkdirAll(dir, 0700); e != nil {
		return e
	}
	f, e := os.CreateTemp(dir, ".undo-*")
	if e != nil {
		return e
	}
	defer os.Remove(f.Name())
	if e = json.NewEncoder(f).Encode(b); e == nil {
		e = f.Sync()
	}
	if closeErr := f.Close(); e == nil {
		e = closeErr
	}
	if e != nil {
		return e
	}
	if e = os.Rename(f.Name(), path); e != nil {
		return e
	}
	if d, e := os.Open(dir); e == nil {
		_ = d.Sync()
		d.Close()
	}
	return nil
}
func (r *Renamer) Run(action string, q RenameRequest) (M, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.Journal == "" {
		dir, e := os.UserConfigDir()
		if e != nil {
			return nil, e
		}
		r.Journal = filepath.Join(dir, "toolbench", "rename-undo.json")
	}
	switch action {
	case "preview":
		r.token = ""
		b, e := plan(q, r.Journal)
		if e != nil {
			return nil, e
		}
		if b.Ready {
			r.token, e = nonce()
			r.pending = b
			r.request = q
		}
		return M{"rows": b.Rows, "ready": b.Ready, "preview": r.token, "root": b.Root}, e
	case "apply":
		if q.Preview == "" || q.Preview != r.token {
			return nil, errors.New("fresh conflict-free preview required")
		}
		r.token = ""
		b, e := plan(r.request, r.Journal)
		if e != nil {
			return nil, e
		}
		if !reflect.DeepEqual(b, r.pending) {
			return nil, errors.New("directory changed, preview again")
		}
		return M{"applied": true}, b.execute(false, func() error { return saveBatch(r.Journal, b) })
	case "history", "undo":
		var b batch
		raw, e := os.ReadFile(r.Journal)
		if errors.Is(e, fs.ErrNotExist) && action == "history" {
			return M{"available": false}, nil
		}
		if e != nil {
			return nil, e
		}
		if json.Unmarshal(raw, &b) != nil || !b.Ready {
			return nil, errors.New("invalid undo journal")
		}
		if action == "history" {
			return M{"available": true, "root": b.Root, "rows": b.Rows}, nil
		}
		r.token = ""
		if e := safeRoot(b.Root); e != nil {
			return nil, e
		}
		for _, row := range b.Rows {
			if !filepath.IsLocal(row.After) {
				return nil, errors.New("invalid journal")
			}
			p := filepath.Join(b.Root, row.After)
			if e = safeRoot(filepath.Dir(p)); e != nil {
				return nil, e
			}
			s, e := os.Lstat(p)
			if e != nil {
				return nil, e
			}
			if s.Mode()&os.ModeSymlink != 0 || reparse(s) || s.IsDir() != row.Dir || !row.Dir && (s.Size() != row.Size || s.ModTime().UnixNano() != row.Modified) {
				return nil, fmt.Errorf("entry changed: %s", row.After)
			}
		}
		return M{"undone": true}, b.execute(true, func() error { return os.Remove(r.Journal) })
	}
	return nil, errors.New("unknown rename action")
}
