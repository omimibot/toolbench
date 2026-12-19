package tools

import (
	"errors"
	"html"
	"regexp"
	"strconv"
	"strings"
)

// Keep quoted strings, escapes, comments and function arguments opaque.
func cssTokens(s string, emit func(string)) error {
	start, depth := 0, 0
	var quote byte
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case c == '\\':
			i++
		case quote != 0:
			if c == quote {
				quote = 0
			}
		case c == '"' || c == 39:
			quote = c
		case strings.HasPrefix(s[i:], "/*"):
			n := strings.Index(s[i+2:], "*/")
			if n < 0 {
				return errors.New("unclosed comment")
			}
			if depth == 0 {
				emit(s[start:i])
				emit(s[i : i+n+4])
				start = i + n + 4
			}
			i += n + 3
		case c == '(':
			depth++
		case c == ')':
			depth--
		case depth == 0 && strings.IndexByte("{};,: \t\r\n\f", c) >= 0:
			emit(s[start:i])
			emit(s[i : i+1])
			start = i + 1
		}
		if depth < 0 {
			return errors.New("unexpected closing parenthesis")
		}
	}
	if depth != 0 || quote != 0 {
		return errors.New("unclosed CSS value")
	}
	emit(s[start:])
	return nil
}

type CSSRequest struct{ Input, Mode string }

var propertyName = regexp.MustCompile(`^[-a-zA-Z_][-a-zA-Z_0-9]*$`)

func CSS(q CSSRequest) (M, error) {
	pretty := q.Mode != "minify"
	if pretty && q.Mode != "beautify" && q.Mode != "" {
		return nil, errors.New("choose beautify or minify")
	}
	var out strings.Builder
	depth := 0
	space, newline, first := false, false, ""
	var statement []string
	declaration := false
	invalid := false
	format := func(t string) {
		if t == "" || invalid {
			return
		}
		if strings.TrimSpace(t) == "" {
			space = pretty || first != "," && (first != ":" || !declaration)
			return
		}
		if t == "}" {
			depth--
			newline = pretty
		}
		if depth < 0 || depth > 64 || out.Len() > 4<<20 {
			invalid = true
			return
		}
		if newline && out.Len() > 0 {
			out.WriteByte('\n')
			out.WriteString(strings.Repeat("  ", depth))
		} else if out.Len() > 0 && (pretty && t == "{" || space && t != "{" && t != "}" && t != ";" && t != "," && first != "") {
			out.WriteByte(' ')
		}
		out.WriteString(t)
		newline, space = false, false
		switch t {
		case "{":
			depth++
			newline = pretty
			first = ""
		case "}", ";":
			newline = pretty
			first = ""
		case ",":
			space = pretty
			first = ","
		case ":":
			space = pretty && declaration && propertyName.MatchString(first)
			first = ":"
		default:
			if first == "" {
				first = t
			} else {
				first = "+"
			}
		}
	}
	// A colon in a nested selector (a:hover) must not become a declaration separator.
	flush := func(end string) {
		declaration = depth > 0 && end != "{"
		for _, token := range statement {
			format(token)
		}
		statement = statement[:0]
		format(end)
	}
	err := cssTokens(q.Input, func(token string) {
		switch token {
		case "{", "}", ";":
			flush(token)
		case "":
		default:
			statement = append(statement, token)
		}
	})
	flush("")
	if err != nil {
		return nil, err
	}
	if invalid || depth != 0 || out.Len() == 0 {
		return nil, errors.New("empty, unbalanced or oversized CSS")
	}
	return M{"output": out.String(), "original_bytes": len(q.Input), "output_bytes": out.Len(), "savings_percent": 100 * float64(len(q.Input)-out.Len()) / float64(len(q.Input))}, nil
}

func camelStyle(s string) string {
	if strings.HasPrefix(s, "--") {
		return strconv.Quote(s)
	}
	if strings.HasPrefix(s, "-ms-") {
		s = s[1:]
	}
	parts := strings.Split(s, "-")
	for i, v := range parts {
		if i > 0 && v != "" {
			parts[i] = strings.ToUpper(v[:1]) + v[1:]
		}
	}
	return strings.Join(parts, "")
}
func reactStyle(s string) (string, error) {
	var fields []string
	var b strings.Builder
	err := cssTokens(s+";", func(t string) {
		if t == ";" {
			k, v, ok := strings.Cut(b.String(), ":")
			b.Reset()
			k = strings.TrimSpace(k)
			if ok && propertyName.MatchString(k) {
				fields = append(fields, camelStyle(k)+": "+strconv.Quote(strings.TrimSpace(v)))
			}
		} else if !strings.HasPrefix(t, "/*") {
			b.WriteString(t)
		}
	})
	return "{{ " + strings.Join(fields, ", ") + " }}", err
}

var reactNames = map[string]string{
	"class":               "className",
	"for":                 "htmlFor",
	"tabindex":            "tabIndex",
	"viewbox":             "viewBox",
	"readonly":            "readOnly",
	"maxlength":           "maxLength",
	"colspan":             "colSpan",
	"rowspan":             "rowSpan",
	"autocomplete":        "autoComplete",
	"autofocus":           "autoFocus",
	"srcset":              "srcSet",
	"contenteditable":     "contentEditable",
	"crossorigin":         "crossOrigin",
	"accept-charset":      "acceptCharset",
	"http-equiv":          "httpEquiv",
	"xlink:href":          "xlinkHref",
	"xmlns:xlink":         "xmlnsXlink",
	"xml:space":           "xmlSpace",
	"preserveaspectratio": "preserveAspectRatio",
	"gradientunits":       "gradientUnits", "gradienttransform": "gradientTransform", "markerwidth": "markerWidth", "markerheight": "markerHeight", "refx": "refX", "refy": "refY", "clippathunits": "clipPathUnits",
}
var tagStart = regexp.MustCompile(`^</?([a-zA-Z][\w:.-]*)`)
var attrStart = regexp.MustCompile(`^[a-zA-Z_:][\w:.-]*`)
var voidHTML = regexp.MustCompile(`^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$`)
var jsxLiteral = strings.NewReplacer("{", "&#123;", "}", "&#125;", ">", "&gt;")

func JSX(q Source) (M, error) {
	s := q.Input
	var b strings.Builder
	bad := errors.New("invalid or incomplete markup")
	for len(s) > 0 {
		if strings.HasPrefix(s, "<!--") {
			comment, rest, ok := strings.Cut(s[4:], "-->")
			if !ok {
				return nil, bad
			}
			b.WriteString("{/*" + strings.ReplaceAll(comment, "*/", "* /") + "*/}")
			s = rest
			continue
		}
		if strings.HasPrefix(s, "<?") || strings.HasPrefix(s, "<!") {
			_, rest, ok := strings.Cut(s, ">")
			if !ok {
				return nil, bad
			}
			s = rest
			continue
		}
		if s[0] != '<' {
			n := strings.IndexByte(s, '<')
			if n < 0 {
				n = len(s)
			}
			b.WriteString(jsxLiteral.Replace(s[:n]))
			s = s[n:]
			continue
		}
		tag := tagStart.FindStringSubmatch(s)
		if tag == nil {
			return nil, bad
		}
		b.WriteString(tag[0])
		s = s[len(tag[0]):]
		for {
			s = strings.TrimLeft(s, " \t\r\n")
			if strings.HasPrefix(s, "/>") {
				b.WriteString(" />")
				s = s[2:]
				break
			}
			if strings.HasPrefix(s, ">") {
				if tag[0][1] != '/' && voidHTML.MatchString(strings.ToLower(tag[1])) {
					b.WriteString(" /")
				}
				b.WriteByte('>')
				s = s[1:]
				break
			}
			key := attrStart.FindString(s)
			if key == "" {
				return nil, bad
			}
			s = strings.TrimLeft(s[len(key):], " \t\r\n")
			lower := strings.ToLower(key)
			if v := reactNames[lower]; v != "" {
				key = v
			} else if !strings.HasPrefix(lower, "data-") && !strings.HasPrefix(lower, "aria-") {
				key = camelStyle(key)
			}
			b.WriteString(" " + key)
			if !strings.HasPrefix(s, "=") {
				continue
			}
			s = strings.TrimLeft(s[1:], " \t\r\n")
			if s == "" {
				return nil, bad
			}
			var value string
			if s[0] == '"' || s[0] == 39 {
				var ok bool
				value, s, ok = strings.Cut(s[1:], s[:1])
				if !ok {
					return nil, bad
				}
			} else {
				n := strings.IndexAny(s, " \t\r\n>")
				if n < 1 {
					return nil, bad
				}
				if s[n] == '>' && s[n-1] == '/' {
					n--
				}
				value, s = s[:n], s[n:]
			}
			if lower == "style" {
				v, err := reactStyle(html.UnescapeString(value))
				if err != nil {
					return nil, err
				}
				b.WriteString("=" + v)
			} else {
				b.WriteString("=\"" + strings.ReplaceAll(value, "\"", "&quot;") + "\"")
			}
		}
	}
	return M{"output": b.String()}, nil
}
