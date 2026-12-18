package tools

import (
	"bytes"
	"encoding/xml"
	"errors"
	"io"
	"regexp"
	"strconv"
	"strings"
)

var svgNumber = regexp.MustCompile(`[-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?`)

func roundSVG(s string, p int) string {
	// A sign or second decimal point can separate adjacent path coordinates.
	// Insert a space before rounding so "1.2.3" cannot become "10".
	var out strings.Builder
	previousNumber := false
	for {
		loc := svgNumber.FindStringIndex(s)
		if loc == nil {
			out.WriteString(s)
			return out.String()
		}
		out.WriteString(s[:loc[0]])
		if previousNumber && loc[0] == 0 {
			out.WriteByte(' ')
		}
		out.WriteString(roundCoordinate(s[loc[0]:loc[1]], p))
		previousNumber = true
		s = s[loc[1]:]
	}
}

func roundCoordinate(n string, p int) string {
	if !strings.Contains(n, ".") || strings.ContainsAny(n, "Ee") {
		return n
	}
	v, e := strconv.ParseFloat(n, 64)
	if e != nil {
		return n
	}
	t := strconv.FormatFloat(v, 'f', p, 64)
	if p > 0 {
		t = strings.TrimRight(strings.TrimRight(t, "0"), ".")
	}
	if t == "-0" {
		return "0"
	}
	return t
}

func editor(s string) bool { return s == "inkscape" || s == "sodipodi" }

// RawToken preserves prefixes. Validate nesting explicitly before emitting qualified names.
func qualified(n xml.Name) xml.Name {
	if n.Space != "" {
		n.Local = n.Space + ":" + n.Local
		n.Space = ""
	}
	return n
}

func SVG(r Request) (M, error) {
	if r.Precision != nil && (*r.Precision < 0 || *r.Precision > 8) {
		return nil, errors.New("precision must be 0–8")
	}
	d := xml.NewDecoder(strings.NewReader(r.Input))
	var buf bytes.Buffer
	enc := xml.NewEncoder(&buf)
	type frame struct {
		name              xml.Name
		skip, text, prune bool
		start, content    int
	}
	var stack []frame
	seen := false
	findings := []string{}
	warn := func(s string) {
		if len(findings) < 100 {
			findings = append(findings, s)
		}
	}
	invalid := errors.New("invalid SVG document")
	for {
		tok, e := d.RawToken()
		if e == io.EOF {
			break
		}
		if e != nil {
			return nil, e
		}
		var parent frame
		if len(stack) > 0 {
			parent = stack[len(stack)-1]
		}
		switch t := tok.(type) {
		case xml.StartElement:
			if len(stack) >= 256 {
				return nil, invalid
			}
			n := strings.ToLower(t.Name.Local)
			if len(stack) == 0 {
				if seen || n != "svg" {
					return nil, invalid
				}
				seen = true
			}
			unsafe := n == "script" || n == "foreignobject"
			if unsafe {
				warn("Removed <" + t.Name.Local + ">")
			}
			f := frame{name: t.Name, skip: parent.skip || unsafe || editor(t.Name.Space) || n == "metadata", text: parent.text || n == "text" || n == "tspan" || n == "style" || n == "title" || n == "desc"}
			attrs := t.Attr[:0]
			for _, a := range t.Attr {
				k := strings.ToLower(a.Name.Local)
				if strings.HasPrefix(k, "on") {
					warn("Removed event attribute " + k)
					continue
				}
				if k == "href" && strings.HasPrefix(strings.ToLower(strings.Join(strings.Fields(a.Value), "")), "javascript:") {
					warn("Removed javascript: href")
					continue
				}
				if editor(a.Name.Space) || a.Name.Space == "xmlns" && editor(k) {
					continue
				}
				if a.Name.Space == "xml" && k == "space" && a.Value == "preserve" {
					f.text = true
				}
				if r.Precision != nil && a.Name.Space == "" {
					switch k {
					case "d", "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "x2", "y1", "y2", "points", "viewbox", "transform", "stroke-width":
						a.Value = roundSVG(a.Value, *r.Precision)
					}
				}
				a.Name = qualified(a.Name)
				attrs = append(attrs, a)
			}
			if !f.skip {
				f.prune = (n == "defs" || n == "g") && len(attrs) == 0
				enc.Flush()
				f.start = buf.Len()
				t.Name = qualified(t.Name)
				t.Attr = attrs
				if e = enc.EncodeToken(t); e != nil {
					return nil, e
				}
				enc.Flush()
				f.content = buf.Len()
			}
			stack = append(stack, f)
		case xml.EndElement:
			if len(stack) == 0 || parent.name != t.Name {
				return nil, invalid
			}
			stack = stack[:len(stack)-1]
			if parent.skip {
				continue
			}
			enc.Flush()
			empty := buf.Len() == parent.content
			t.Name = qualified(t.Name)
			if e = enc.EncodeToken(t); e != nil {
				return nil, e
			}
			if empty {
				enc.Flush()
				if parent.prune {
					buf.Truncate(parent.start)
				} else {
					// Keep the encoder balanced while using the shorter XML empty tag.
					buf.Truncate(parent.content - 1)
					buf.WriteString("/>")
				}
			}
		case xml.CharData:
			if parent.skip || !parent.text && len(bytes.TrimSpace(t)) == 0 {
				continue
			}
			if len(stack) == 0 {
				return nil, invalid
			}
			if e = enc.EncodeToken(t); e != nil {
				return nil, e
			}
		case xml.Directive:
			return nil, errors.New("SVG directives are unsupported")
		}
	}
	if !seen || len(stack) != 0 {
		return nil, invalid
	}
	if e := enc.Close(); e != nil {
		return nil, e
	}
	return M{"output": buf.String(), "findings": findings, "original_bytes": len(r.Input), "optimized_bytes": buf.Len(), "saved_percent": 100 * float64(len(r.Input)-buf.Len()) / float64(len(r.Input))}, nil
}
