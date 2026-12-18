package convert

import (
	"bytes"
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"regexp"
	"sort"
	"strings"
)

type object = map[string]any

var keyPattern = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_-]*$`)
var envKey = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*$`)
var separator = regexp.MustCompile(`^:?-+:?$`)

func keys(m object) []string {
	var a []string
	for k := range m {
		a = append(a, k)
	}
	sort.Strings(a)
	return a
}
func literal(v any) string { b, _ := json.Marshal(v); return string(b) }
func parseJSON(s string) (any, error) {
	if !json.Valid([]byte(s)) {
		return nil, errors.New("invalid JSON")
	}
	d := json.NewDecoder(strings.NewReader(s))
	d.UseNumber()
	var v any
	err := d.Decode(&v)
	return v, err
}

// Bound repeated table keys and indentation before allocating formatted output.
func budget(v any, depth int, remaining *int) bool {
	*remaining -= 8 + depth*2
	if depth > 64 || *remaining < 0 {
		return false
	}
	switch x := v.(type) {
	case object:
		for k, c := range x {
			*remaining -= len(k)
			if !budget(c, depth+1, remaining) {
				return false
			}
		}
	case []any:
		for _, c := range x {
			if !budget(c, depth+1, remaining) {
				return false
			}
		}
	}
	return true
}

// Data converts a single offline document using the subsets described in README.
func Data(from, to, input string) (string, error) {
	if len(input) > 1<<20 {
		return "", errors.New("input exceeds 1 MiB")
	}
	var v any
	var err error
	switch from {
	case "json":
		v, err = parseJSON(input)
	case "csv", "markdown":
		v, err = readRows(input, from)
	case "yaml":
		v, err = readYAML(input)
	case "env", "toml":
		v, err = assignments(input, from)
	default:
		return "", errors.New("unknown source format")
	}
	if err != nil {
		return "", err
	}
	remaining := 16 << 20
	if !budget(v, 0, &remaining) {
		return "", errors.New("document is too deeply nested or too large to format")
	}
	var b bytes.Buffer
	switch to {
	case "json":
		raw, e := json.MarshalIndent(v, "", "  ")
		return string(raw), e
	case "markdown", "csv":
		return writeRows(v, to)
	case "yaml":
		err = writeYAML(&b, v, "")
	case "env", "toml":
		m, ok := v.(object)
		if !ok {
			return "", errors.New("expected a top-level map")
		}
		err = writeMap(&b, m, to, "")
	default:
		return "", errors.New("unknown destination format")
	}
	return b.String(), err
}

func cells(line string) []string {
	line = strings.TrimSpace(line)
	line = strings.TrimPrefix(line, "|")
	var row []string
	var b strings.Builder
	escaped := false
	for _, c := range line {
		if escaped {
			if c != '|' && c != '\\' {
				b.WriteByte('\\')
			}
			b.WriteRune(c)
			escaped = false
		} else if c == '\\' {
			escaped = true
		} else if c == '|' {
			row = append(row, strings.TrimSpace(b.String()))
			b.Reset()
		} else {
			b.WriteRune(c)
		}
	}
	if escaped {
		b.WriteByte('\\')
	}
	if b.Len() > 0 {
		row = append(row, strings.TrimSpace(b.String()))
	}
	return row
}
func readRows(s, f string) (any, error) {
	var rows [][]string
	if f == "csv" {
		var e error
		rows, e = csv.NewReader(strings.NewReader(s)).ReadAll()
		if e != nil {
			return nil, e
		}
	} else {
		for i, l := range strings.Split(strings.TrimSpace(s), "\n") {
			r := cells(l)
			if i == 1 {
				if len(r) != len(rows[0]) {
					return nil, errors.New("invalid table delimiter")
				}
				for _, c := range r {
					if !separator.MatchString(c) {
						return nil, errors.New("expected Markdown separator")
					}
				}
				continue
			}
			rows = append(rows, r)
		}
	}
	if len(rows) < 2 || len(rows[0]) == 0 {
		return nil, errors.New("expected header and data rows")
	}
	if len(rows) > 50001 || len(rows[0]) > 2048 || len(rows)*len(rows[0]) > 250000 {
		return nil, errors.New("table too large")
	}
	for _, k := range rows[0] {
		if len(k) > 1024 {
			return nil, errors.New("column name too long")
		}
	}
	out := []any{}
	for i, r := range rows[1:] {
		if len(r) != len(rows[0]) {
			return nil, fmt.Errorf("row %d has wrong width", i+2)
		}
		m := object{}
		for j, k := range rows[0] {
			if k == "" || m[k] != nil {
				return nil, errors.New("empty or duplicate column")
			}
			m[k] = r[j]
		}
		out = append(out, m)
	}
	return out, nil
}
func scalar(v any) (string, error) {
	switch x := v.(type) {
	case string:
		return x, nil
	case object, []any:
		return "", errors.New("nested values require JSON, YAML or TOML")
	}
	return literal(v), nil
}

var escapeCell = strings.NewReplacer("\\", "\\\\", "|", "\\|")

func writeRows(v any, f string) (string, error) {
	rows, ok := v.([]any)
	if !ok {
		rows = []any{v}
	}
	if len(rows) == 0 {
		return "", errors.New("empty table")
	}
	var b bytes.Buffer
	w := csv.NewWriter(&b)
	write := func(r []string) error {
		if f == "csv" {
			return w.Write(r)
		}
		b.WriteString("|")
		for _, s := range r {
			if strings.ContainsAny(s, "\n\r") {
				return errors.New("multiline Markdown cell")
			}
			b.WriteString(" " + escapeCell.Replace(s) + " |")
		}
		b.WriteByte('\n')
		return nil
	}
	var head []string
	for i, x := range rows {
		m, ok := x.(object)
		if !ok || len(m) == 0 {
			return "", errors.New("expected nonempty row maps")
		}
		if i == 0 {
			head = keys(m)
			if head[0] == "" {
				return "", errors.New("empty column")
			}
			if e := write(head); e != nil {
				return "", e
			}
			if f == "markdown" {
				b.WriteString("|" + strings.Repeat(" --- |", len(head)) + "\n")
			}
		}
		if len(m) != len(head) {
			return "", errors.New("inconsistent columns")
		}
		var r []string
		for _, k := range head {
			y, ok := m[k]
			if !ok {
				return "", errors.New("inconsistent columns")
			}
			s, e := scalar(y)
			if e != nil {
				return "", e
			}
			r = append(r, s)
		}
		if e := write(r); e != nil {
			return "", e
		}
	}
	w.Flush()
	return b.String(), w.Error()
}

func tomlValue(v any) bool {
	switch x := v.(type) {
	case nil, object:
		return false
	case []any:
		for _, a := range x {
			if !tomlValue(a) {
				return false
			}
		}
	}
	return true
}
func assignments(s, f string) (any, error) {
	root := object{}
	m := root
	seen := map[string]bool{}
	for i, l := range strings.Split(s, "\n") {
		l = strings.TrimSpace(l)
		if l == "" || strings.HasPrefix(l, "#") {
			continue
		}
		bad := fmt.Errorf("line %d: unsupported %s assignment or duplicate key", i+1, f)
		if f == "toml" && strings.HasPrefix(l, "[") && strings.HasSuffix(l, "]") {
			path := l[1 : len(l)-1]
			if seen[path] || strings.Count(path, ".") > 64 {
				return nil, bad
			}
			seen[path] = true
			m = root
			for _, k := range strings.Split(path, ".") {
				if !keyPattern.MatchString(k) {
					return nil, bad
				}
				if _, ok := m[k]; !ok {
					m[k] = object{}
				}
				m, _ = m[k].(object)
				if m == nil {
					return nil, bad
				}
			}
			continue
		}
		k, a, ok := strings.Cut(l, "=")
		k = strings.TrimSpace(k)
		a = strings.TrimSpace(a)
		if !ok || !keyPattern.MatchString(k) || m[k] != nil {
			return nil, bad
		}
		if f == "env" {
			if !envKey.MatchString(k) {
				return nil, bad
			}
			if strings.HasPrefix(a, "'") && len(a) >= 2 && strings.HasSuffix(a, "'") {
				a = a[1 : len(a)-1]
			} else if strings.HasPrefix(a, "\"") {
				if json.Unmarshal([]byte(a), &a) != nil {
					return nil, bad
				}
			} else if strings.HasPrefix(a, "'") {
				return nil, bad
			}
			m[k] = a
		} else {
			x, e := parseJSON(a)
			if e != nil || !tomlValue(x) || strings.Contains(a, `\/`) {
				return nil, bad
			}
			m[k] = x
		}
	}
	return root, nil
}
func writeMap(b *bytes.Buffer, m object, f, path string) error {
	for _, k := range keys(m) {
		v := m[k]
		if !keyPattern.MatchString(k) {
			return fmt.Errorf("unsupported key %q", k)
		}
		if f == "env" {
			s, e := scalar(v)
			if e != nil {
				return e
			}
			if !envKey.MatchString(k) {
				return errors.New("invalid env key")
			}
			fmt.Fprintf(b, "%s=%s\n", k, literal(s))
			continue
		}
		if _, ok := v.(object); ok {
			continue
		}
		if !tomlValue(v) {
			return errors.New("TOML cannot encode null or arrays of maps")
		}
		fmt.Fprintf(b, "%s = %s\n", k, literal(v))
	}
	for _, k := range keys(m) {
		if child, ok := m[k].(object); ok {
			if strings.Count(path, ".") > 64 {
				return errors.New("table nesting too deep")
			}
			fmt.Fprintf(b, "[%s%s]\n", path, k)
			if e := writeMap(b, child, f, path+k+"."); e != nil {
				return e
			}
		}
	}
	return nil
}

type yamlLine struct {
	indent int
	text   string
}

func pair(s string) (string, string, bool) {
	k, a, ok := strings.Cut(s, ":")
	return k, strings.TrimSpace(a), ok && keyPattern.MatchString(k) && (a == "" || strings.HasPrefix(a, " "))
}
func listItem(s string) bool { return s == "-" || strings.HasPrefix(s, "- ") }
func readYAML(s string) (any, error) {
	var lines []yamlLine
	for _, l := range strings.Split(s, "\n") {
		t := strings.TrimSpace(l)
		if t == "" || strings.HasPrefix(t, "#") {
			continue
		}
		if strings.Contains(l, "\t") {
			return nil, errors.New("YAML tabs unsupported")
		}
		n := len(l) - len(strings.TrimLeft(l, " "))
		if listItem(t) {
			a := strings.TrimSpace(t[1:])
			if _, _, ok := pair(a); ok {
				lines = append(lines, yamlLine{n, "-"})
				n += len(t) - len(a)
				t = a
			}
		}
		lines = append(lines, yamlLine{n, t})
	}
	i := 0
	bad := errors.New("unsupported YAML syntax, duplicate key or inconsistent indentation")
	var block func(int) (any, error)
	block = func(depth int) (any, error) {
		if depth > 64 || i >= len(lines) {
			return nil, bad
		}
		n := lines[i].indent
		list := listItem(lines[i].text)
		m := object{}
		var arr []any
		for i < len(lines) && lines[i].indent == n {
			t := lines[i].text
			i++
			k, a, ok := pair(t)
			if list {
				if !listItem(t) {
					return nil, bad
				}
				a = strings.TrimSpace(t[1:])
			} else if !ok {
				if len(m) > 0 {
					return nil, bad
				}
				return yamlScalar(t)
			} else if _, dup := m[k]; dup {
				return nil, bad
			}
			var v any
			var e error
			if a == "" {
				if i >= len(lines) || lines[i].indent <= n {
					return nil, bad
				}
				v, e = block(depth + 1)
			} else {
				v, e = yamlScalar(a)
			}
			if e != nil {
				return nil, e
			}
			if list {
				arr = append(arr, v)
			} else {
				m[k] = v
			}
		}
		if list {
			return arr, nil
		}
		return m, nil
	}
	if len(lines) == 0 || lines[0].indent != 0 {
		return nil, bad
	}
	v, e := block(0)
	if e != nil {
		return nil, e
	}
	if i != len(lines) {
		return nil, bad
	}
	return v, nil
}
func yamlScalar(s string) (any, error) {
	if v, e := parseJSON(s); e == nil {
		return v, nil
	}
	if len(s) >= 2 && s[0] == '\'' && s[len(s)-1] == '\'' {
		return strings.ReplaceAll(s[1:len(s)-1], "''", "'"), nil
	}
	if strings.ContainsAny(s[:1], "!&*|>{}[]\"'#%@\x60?,") || strings.Contains(s, ": ") || strings.Contains(s, " #") || s == "---" || s == "..." || listItem(s) {
		return nil, errors.New("unsupported YAML scalar, use a JSON-quoted string")
	}
	return s, nil
}
func writeYAML(b *bytes.Buffer, v any, p string) error {
	if len(p) > 128 {
		return errors.New("YAML nesting too deep")
	}
	item := func(k string, x any) error {
		b.WriteString(p + k)
		m, _ := x.(object)
		a, _ := x.([]any)
		if len(m)+len(a) > 0 {
			b.WriteByte('\n')
			return writeYAML(b, x, p+"  ")
		}
		b.WriteString(" " + literal(x) + "\n")
		return nil
	}
	switch x := v.(type) {
	case object:
		if len(x) > 0 {
			for _, k := range keys(x) {
				if !keyPattern.MatchString(k) {
					return fmt.Errorf("unsupported YAML key %q", k)
				}
				if e := item(k+":", x[k]); e != nil {
					return e
				}
			}
			return nil
		}
	case []any:
		if len(x) > 0 {
			for _, a := range x {
				if e := item("-", a); e != nil {
					return e
				}
			}
			return nil
		}
	}
	b.WriteString(literal(v) + "\n")
	return nil
}
