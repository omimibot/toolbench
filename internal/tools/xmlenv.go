package tools

import (
	"encoding/xml"
	"fmt"
	"io"
	"regexp"
	"sort"
	"strings"
)

type XMLRequest struct{ Input, Mode string }

// Keep original token spelling so namespace prefixes, entities and CDATA survive.
type xmlPiece struct {
	raw           string
	depth, parent int
	space, mixed  bool
}

func XML(q XMLRequest) (M, error) {
	if q.Mode != "" && q.Mode != "format" && q.Mode != "minify" && q.Mode != "validate" {
		return nil, fmt.Errorf("unknown XML mode")
	}
	s := strings.TrimPrefix(q.Input, "\ufeff")
	d := xml.NewDecoder(strings.NewReader(s))
	var parts []xmlPiece
	stack := []int{}
	elements, attrs := 0, 0
	hasDoctype := false
	result := func(valid bool) M { return M{"valid": valid, "elements": elements, "attributes": attrs} }
	invalid := func(msg string) (M, error) {
		line, column := d.InputPos()
		m := result(false)
		m["line"], m["column"], m["error"] = line, column, msg
		return m, nil
	}
	for {
		start := d.InputOffset()
		tok, err := d.Token()
		if err == io.EOF {
			break
		}
		if err != nil {
			return invalid(err.Error())
		}
		p := xmlPiece{raw: s[start:d.InputOffset()], depth: len(stack), parent: -1}
		if p.depth > 0 {
			p.parent = stack[p.depth-1]
		}
		switch t := tok.(type) {
		case xml.StartElement:
			if p.depth == 0 && elements > 0 {
				return invalid("multiple root elements")
			}
			if p.depth >= 256 {
				return nil, fmt.Errorf("XML exceeds 256 levels")
			}
			elements++
			attrs += len(t.Attr)
			seen := map[xml.Name]bool{}
			for _, a := range t.Attr {
				if seen[a.Name] {
					return invalid("duplicate attribute " + a.Name.Local)
				}
				seen[a.Name] = true
				if a.Name.Space == "http://www.w3.org/XML/1998/namespace" && a.Name.Local == "space" && a.Value == "preserve" {
					p.mixed = true
				}
			}
			stack = append(stack, len(parts))
		case xml.EndElement:
			stack = stack[:p.depth-1]
			p.depth--

			// Empty and whitespace-only elements keep their exact content.
			if len(parts) == p.parent+1 || (len(parts) == p.parent+2 && parts[p.parent+1].space) {
				parts[p.parent].mixed = true
			}
			if p.raw == "" {
				continue
			}
		case xml.CharData:
			p.space = strings.Trim(p.raw, " \n\r\t") == ""
			if !p.space {
				if p.parent < 0 {
					return invalid("text outside root element")
				}
				parts[p.parent].mixed = true
			}
		case xml.ProcInst:
			if strings.EqualFold(t.Target, "xml") && (start != 0 || t.Target != "xml") {
				return invalid("misplaced XML declaration")
			}
		case xml.Directive:
			if hasDoctype || elements != 0 || !strings.HasPrefix(string(t), "DOCTYPE ") {
				return invalid("invalid XML directive")
			}
			hasDoctype = true
		}
		parts = append(parts, p)
	}
	if elements == 0 {
		return invalid("missing root element")
	}
	m := result(true)
	if q.Mode == "validate" {
		m["output"] = "Valid XML"
		return m, nil
	}
	var out strings.Builder
	for i, p := range parts {
		mixed := p.parent >= 0 && parts[p.parent].mixed
		if mixed {
			parts[i].mixed = true
		}
		if !mixed {
			if p.space {
				continue
			}
			if q.Mode != "minify" && out.Len() > 0 {
				if out.Len()+2*p.depth > 4<<20 {
					return nil, fmt.Errorf("formatted XML exceeds 4 MiB")
				}
				out.WriteByte('\n')
				out.WriteString(strings.Repeat("  ", p.depth))
			}
		}
		out.WriteString(p.raw)
	}
	m["output"] = out.String()
	return m, nil
}

type EnvRequest struct{ Input, Other string }

var envKey = regexp.MustCompile(`^[a-zA-Z_][a-zA-Z0-9_]*$`)

func EnvDiff(q EnvRequest) (M, error) {
	warnings := []string{}
	parse := func(label, s string) map[string]string {
		values := map[string]string{}
		for i, line := range strings.Split(s, "\n") {
			line = strings.TrimSpace(line)
			if line == "" || strings.HasPrefix(line, "#") {
				continue
			}
			warn := func(msg string) { warnings = append(warnings, fmt.Sprintf("%s line %d: %s", label, i+1, msg)) }
			k, v, ok := strings.Cut(strings.TrimPrefix(line, "export "), "=")
			k = strings.TrimSpace(k)
			if !ok || !envKey.MatchString(k) {
				warn("invalid assignment")
				continue
			}
			if _, ok := values[k]; ok {
				warn("duplicate key " + k)
			}
			v = strings.TrimSpace(v)
			if len(v) > 0 && (v[0] == '\'' || v[0] == '"') {
				j := 1
				for ; j < len(v) && v[j] != v[0]; j++ {
					if v[j] == '\\' {
						j++
					}
				}
				if j >= len(v) {
					warn("unterminated quote for " + k)
				} else {
					v = v[1:j]
				}
			} else {
				for j, c := range v {
					if c == '#' && (j == 0 || v[j-1] == ' ' || v[j-1] == '\t') {
						v = strings.TrimSpace(v[:j])
						break
					}
				}
				if strings.ContainsAny(v, " \t") {
					warn("unquoted space in " + k)
				}
			}
			values[k] = v
		}
		return values
	}
	a, b := parse("A", q.Input), parse("B", q.Other)
	missing, added, changed, keys := []string{}, []string{}, []string{}, []string{}
	for k, v := range a {
		keys = append(keys, k)
		if w, ok := b[k]; !ok {
			missing = append(missing, k)
		} else if w != v {
			changed = append(changed, k)
		}
	}
	for k := range b {
		if _, ok := a[k]; !ok {
			added = append(added, k)
			keys = append(keys, k)
		}
	}
	for _, list := range [][]string{missing, added, changed, keys} {
		sort.Strings(list)
	}
	var out strings.Builder
	for _, k := range keys {
		out.WriteString(k + "=REDACTED\n")
	}
	return M{"output": out.String(), "missing": missing, "added": added, "changed": changed, "warnings": warnings}, nil
}
