package tools

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"regexp"
	"sort"
	"strconv"
	"strings"
)

var jsonLimit = errors.New("JSON exceeds depth, work or result limit")
var selector = regexp.MustCompile(`^(?:(\.\.?)([a-zA-Z_][a-zA-Z_0-9-]*)|\['((?:[^'\\]|\\['\\])*)'\]|\[(\*|-?[0-9]+)\])`)
var simpleKey = regexp.MustCompile(`^[a-zA-Z_][a-zA-Z_0-9-]*$`)

func parseDocument(s string) (any, error) {
	d := json.NewDecoder(strings.NewReader(s))
	d.UseNumber()
	var v any
	if err := d.Decode(&v); err != nil {
		return nil, err
	}
	if d.Decode(new(any)) != io.EOF {
		return nil, errors.New("expected one JSON value")
	}
	var check func(any, int) error
	check = func(v any, n int) error {
		if n > 64 {
			return jsonLimit
		}
		switch x := v.(type) {
		case M:
			for _, c := range x {
				if err := check(c, n+1); err != nil {
					return err
				}
			}
		case []any:
			for _, c := range x {
				if err := check(c, n+1); err != nil {
					return err
				}
			}
		}
		return nil
	}
	return v, check(v, 1)
}

func childPath(p, k string) string {
	if simpleKey.MatchString(k) {
		return p + "." + k
	}
	return p + "['" + strings.NewReplacer("\\", "\\\\", "'", "\\'").Replace(k) + "']"
}

func sortedKeys(a, b M) []string {
	keys := make([]string, 0, len(a)+len(b))
	for k := range a {
		keys = append(keys, k)
	}
	for k := range b {
		if _, ok := a[k]; !ok {
			keys = append(keys, k)
		}
	}
	sort.Strings(keys)
	return keys
}

func JSONQuery(r Request) (M, error) {
	s, ok := strings.CutPrefix(r.Path, "$")
	if !ok || len(s) > 4096 {
		return nil, errors.New("expected JSONPath starting with $")
	}
	var steps [][]string
	for s != "" {
		m := selector.FindStringSubmatch(s)
		if m == nil || len(steps) >= 64 {
			return nil, errors.New("invalid or excessive JSONPath selectors")
		}
		if m[1] == "" && m[4] == "" {
			m[2] = strings.NewReplacer("\\'", "'", "\\\\", "\\").Replace(m[3])
		}
		steps = append(steps, m)
		s = s[len(m[0]):]
	}
	v, e := parseDocument(r.Input)
	if e != nil {
		return nil, e
	}
	matches := []M{}
	budget := 8 << 20
	var visit func(any, string, int) error
	visit = func(v any, p string, i int) error {
		budget -= len(p) + 16
		if budget < 0 {
			return jsonLimit
		}
		if i == len(steps) {
			b, e := json.MarshalIndent(v, "", "  ")
			budget -= len(b)
			if e != nil || budget < 0 || len(matches) >= 1000 {
				return jsonLimit
			}
			matches = append(matches, M{"path": p, "value": v, "formatted": string(b)})
			return nil
		}
		m := steps[i]
		deep := m[1] == ".."
		idx := m[4]
		switch x := v.(type) {
		case M:
			if idx == "" {
				if c, ok := x[m[2]]; ok {
					if e := visit(c, childPath(p, m[2]), i+1); e != nil {
						return e
					}
				}
			}
			if deep || idx == "*" {
				for _, k := range sortedKeys(x, nil) {
					next := i
					if !deep {
						next++
					}
					if e := visit(x[k], childPath(p, k), next); e != nil {
						return e
					}
				}
			}
		case []any:
			if deep || idx == "*" {
				for j, c := range x {
					next := i
					if !deep {
						next++
					}
					if e := visit(c, fmt.Sprintf("%s[%d]", p, j), next); e != nil {
						return e
					}
				}
			} else if idx != "" {
				j, e := strconv.Atoi(idx)
				if e != nil {
					return e
				}
				if j < 0 {
					j += len(x)
				}
				if j >= 0 && j < len(x) {
					return visit(x[j], fmt.Sprintf("%s[%d]", p, j), i+1)
				}
			}
		}
		return nil
	}
	if e = visit(v, "$", 0); e != nil {
		return nil, e
	}
	return M{"matches": matches, "count": len(matches)}, nil
}

func JSONDiff(r Request) (M, error) {
	a, e := parseDocument(r.Input)
	if e != nil {
		return nil, e
	}
	b, e := parseDocument(r.Other)
	if e != nil {
		return nil, e
	}
	counts := map[string]int{"added": 0, "removed": 0, "changed": 0}
	entries := []M{}
	budget := 8 << 20
	var diff func(string, any, any, bool, bool) error
	diff = func(p string, a, b any, left, right bool) error {
		budget -= len(p) + 8
		if budget < 0 {
			return jsonLimit
		}
		kind := "changed"
		if !left {
			kind = "added"
		} else if !right {
			kind = "removed"
		} else {
			if x, ok := a.(M); ok {
				if y, ok := b.(M); ok {
					for _, k := range sortedKeys(x, y) {
						v, l := x[k]
						w, r := y[k]
						if e := diff(childPath(p, k), v, w, l, r); e != nil {
							return e
						}
					}
					return nil
				}
			}
			if x, ok := a.([]any); ok {
				if y, ok := b.([]any); ok {
					for j := 0; j < len(x) || j < len(y); j++ {
						var v, w any
						if j < len(x) {
							v = x[j]
						}
						if j < len(y) {
							w = y[j]
						}
						if e := diff(fmt.Sprintf("%s[%d]", p, j), v, w, j < len(x), j < len(y)); e != nil {
							return e
						}
					}
					return nil
				}
			}
			switch a.(type) {
			case M, []any:
			default:
				if a == b {
					return nil
				}
			}
		}
		if len(entries) >= 1000 {
			return jsonLimit
		}
		entry := M{}
		if left {
			entry["old"] = a
		}
		if right {
			entry["new"] = b
		}
		// Render before the browser converts large JSON integers to float64.
		formatted, err := json.MarshalIndent(entry, "", "  ")
		budget -= len(formatted)
		if err != nil || budget < 0 {
			return jsonLimit
		}
		entry["formatted"] = string(formatted)
		entry["path"], entry["type"] = p, kind
		entries = append(entries, entry)
		counts[kind]++
		return nil
	}
	if e = diff("$", a, b, true, true); e != nil {
		return nil, e
	}
	return M{"entries": entries, "summary": counts}, nil
}
