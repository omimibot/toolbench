package tools

import (
	"archive/tar"
	"archive/zip"
	"bytes"
	"compress/bzip2"
	"compress/gzip"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

func Archive(r Request) (M, error) {
	b, e := read(r)
	if e != nil {
		return nil, e
	}
	k := magic(b)
	entries := []M{}
	flags := hunt(string(b))
	if k != "ZIP" {
		flags = nil
	}
	seen := map[string]bool{}
	remaining := int64(16 << 20)
	m := M{"format": k, "trailing": tail(b, k)}
	inspect := func(name string, link bool, comment string, extra []byte, src io.Reader) error {
		if len(entries) >= 10000 {
			return errors.New("archive entry limit exceeded")
		}
		if len(flags) < 256 {
			flags = append(flags, hunt(name+" "+comment+" "+string(extra))...)
		}
		p := strings.ReplaceAll(name, "\\", "/")
		clean := strings.ToLower(path.Clean(p))
		warnings := []string{}
		if strings.HasPrefix(p, "/") || strings.Contains("/"+p+"/", "/../") || len(p) > 1 && p[1] == ':' {
			warnings = append(warnings, "unsafe path")
		}
		if link {
			warnings = append(warnings, "link")
		}
		if seen[clean] {
			warnings = append(warnings, "shadowed duplicate")
		}
		seen[clean] = true
		if src != nil {
			v, err := io.ReadAll(io.LimitReader(src, remaining+1))
			if err != nil {
				return err
			}
			remaining -= int64(len(v))
			if remaining < 0 {
				return errors.New("expanded archive exceeds 16 MiB")
			}
			if len(flags) < 256 {
				flags = append(flags, hunt(string(v))...)
			}
		}
		entries = append(entries, M{"name": name, "warnings": warnings, "comment": comment, "extra": hex.EncodeToString(extra)})
		return nil
	}
	if k == "ZIP" {
		z, e := zip.NewReader(bytes.NewReader(b), int64(len(b)-m["trailing"].(int)))
		if e != nil {
			return nil, e
		}
		m["comment"] = z.Comment
		for _, f := range z.File {
			src, e := f.Open()
			if e != nil {
				return nil, e
			}
			e = inspect(f.Name, f.Mode()&os.ModeSymlink != 0, f.Comment, f.Extra, src)
			src.Close()
			if e != nil {
				return nil, e
			}
		}
	} else {
		var rd io.Reader = bytes.NewReader(b)
		if k == "GZIP" {
			z, e := gzip.NewReader(rd)
			if e != nil {
				return nil, e
			}
			defer z.Close()
			rd = z
		} else if k == "BZIP2" {
			rd = bzip2.NewReader(rd)
		}
		limited := &io.LimitedReader{R: rd, N: 32 << 20}
		tr := tar.NewReader(limited)
		m["format"] = "TAR"
		for {
			h, e := tr.Next()
			if e == io.EOF {
				break
			}
			if e != nil {
				return nil, e
			}
			if e = inspect(h.Name, h.Typeflag == tar.TypeSymlink || h.Typeflag == tar.TypeLink, "", nil, tr); e != nil {
				return nil, e
			}
		}
		if limited.N == 0 || len(entries) == 0 {
			return nil, errors.New("empty, oversized or unsupported archive")
		}
		rest, e := io.ReadAll(limited)
		if e != nil || limited.N == 0 {
			return nil, errors.New("invalid archive trailer")
		}
		rest = bytes.TrimLeft(rest, "\x00")
		m["trailing"] = len(rest)
		if len(flags) < 256 {
			flags = append(flags, hunt(string(rest))...)
		}
	}
	m["entries"] = entries
	unique := []string{}
	found := map[string]bool{}
	for _, v := range flags {
		if !found[v] {
			unique = append(unique, v)
			found[v] = true
		}
	}
	m["flags"] = unique
	return m, nil
}

func Ignore(r Request) (M, error) {
	sets := map[string]string{".gitignore": r.Input, "comparison": r.Other}
	if r.Path != "" {
		sets = map[string]string{}
		for _, name := range []string{".gitignore", ".dockerignore", ".npmignore"} {
			b, e := read(Request{Path: filepath.Join(r.Path, name)})
			if e == nil {
				sets[name] = string(b)
			} else if !os.IsNotExist(e) {
				return nil, e
			}
		}
		if len(sets) == 0 {
			return nil, errors.New("no ignore files found")
		}
	}
	rules := map[string][]string{}
	all := map[string]int{}
	dead := []string{}
	why := M{}
	for name, s := range sets {
		excluded := map[string]bool{}
		unique := map[string]bool{}
		last := ""
		ignored := false
		for _, line := range strings.Split(s, "\n") {
			line = strings.TrimSpace(line)
			if line == "" || strings.HasPrefix(line, "#") {
				continue
			}
			if !unique[line] {
				unique[line] = true
				rules[name] = append(rules[name], line)
				all[line]++
			}
			neg := strings.HasPrefix(line, "!")
			p := strings.Trim(strings.TrimPrefix(line, "!"), "/")
			blocked := false
			if neg && name != ".dockerignore" {
				for dir := path.Dir(p); dir != "." && dir != "/"; dir = path.Dir(dir) {
					if excluded[dir] {
						dead = append(dead, name+" "+line)
						blocked = true
						break
					}
				}
			}
			if blocked {
				continue
			}
			excluded[p] = !neg
			target := strings.Trim(r.Target, "/")
			parts := strings.Split(target, "/")
			for i := range parts {
				v := strings.Join(parts[:i+1], "/")
				if !strings.Contains(p, "/") && !strings.HasPrefix(strings.TrimPrefix(line, "!"), "/") {
					v = parts[i]
				}
				match, _ := path.Match(p, v)
				if strings.HasPrefix(p, "**/") {
					match, _ = path.Match(p[3:], parts[i])
				}
				if match || strings.HasSuffix(p, "/**") && strings.HasPrefix(v, strings.TrimSuffix(p, "**")) {
					last = line
					ignored = !neg
				}
			}
		}
		why[name] = M{"ignored": ignored, "rule": last}
	}
	drift := map[string][]string{}
	for k, a := range rules {
		for _, v := range a {
			if all[v] < len(sets) {
				drift[k] = append(drift[k], v)
			}
		}
	}
	return M{"drift": drift, "dead_negations": dead, "explain": why}, nil
}

var nested = regexp.MustCompile(`\(([^()]*)\)(?:[*+]|\{\d+,\d*\})`)
var quantified = regexp.MustCompile(`[*+]|\{\d+,\d*\}`)

func Regex(r Request) (M, error) {
	if len(r.Input) > 8192 {
		return nil, errors.New("pattern too long")
	}
	if exe, e := exec.LookPath("reproof"); e == nil {
		ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
		defer cancel()
		b, _ := exec.CommandContext(ctx, exe, "--format", "json", "--", r.Input).Output()
		if json.Valid(b) {
			return M{"engine": "reproof", "report": json.RawMessage(b)}, nil
		}
	}
	warnings := []string{}
	for _, m := range nested.FindAllStringSubmatch(r.Input, -1) {
		if quantified.MatchString(m[1]) {
			warnings = append(warnings, "nested quantifier "+m[0])
		}
		parts := strings.Split(strings.TrimPrefix(m[1], "?:"), "|")
		overlap := false
		for i, a := range parts {
			for _, b := range parts[:i] {
				if strings.HasPrefix(a, b) || strings.HasPrefix(b, a) {
					overlap = true
					break
				}
			}
			if overlap {
				warnings = append(warnings, "overlapping alternatives "+m[0])
				break
			}
		}
	}
	return M{"engine": "static heuristic", "warnings": warnings, "risk": len(warnings) > 0}, nil
}
