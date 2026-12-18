package tools

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"html"
	"net/url"
	"regexp"
	"strconv"
	"strings"

	"github.com/omimibot/toolbench/internal/bitmap"
)

func ASCII(r Request) (M, error) {
	if r.Mode == "escape" || r.Mode == "unescape" {
		s, e := escapeString(r.Input, r.Format, r.Mode == "unescape")
		return M{"output": s}, e
	}
	if r.Mode != "" && r.Mode != "banner" || len(r.Input) == 0 || len(r.Input) > 256 || !bitmap.Valid(r.Input) {
		return nil, errors.New("expected 1–256 printable ASCII characters")
	}
	width := 6*len(r.Input) - 1
	scale := 1
	switch r.Style {
	case "block", "":
		scale = 2
	case "boxed", "double", "compact":
	default:
		return nil, errors.New("invalid banner style")
	}
	var rows []string
	for y := 0; y < 7; y++ {
		var line strings.Builder
		for x := 0; x < width; x++ {
			pixel := " "
			if bitmap.Pixel(r.Input, x, y) {
				pixel = "#"
			}
			line.WriteString(strings.Repeat(pixel, scale))
		}
		rows = append(rows, line.String())
	}
	if r.Style == "boxed" || r.Style == "double" {
		edge, side := "+"+strings.Repeat("-", width+2)+"+", "|"
		if r.Style == "double" {
			edge = "+" + strings.Repeat("=", width+2) + "+"
			side = "||"
			edge = "+" + edge + "+"
		}
		for i, row := range rows {
			rows[i] = side + " " + row + " " + side
		}
		rows = append(append([]string{edge}, rows...), edge)
	}
	return M{"output": strings.Join(rows, "\n")}, nil
}

func escapeString(s, format string, undo bool) (string, error) {
	invalid := errors.New("invalid escaped string or format")
	switch format {
	case "json":
		if undo {
			var v string
			if !strings.HasPrefix(s, "\"") {
				return "", invalid
			}
			e := json.Unmarshal([]byte(s), &v)
			return v, e
		}
		b, _ := json.Marshal(s)
		return string(b), nil
	case "go":
		if undo {
			return strconv.Unquote(s)
		}
		return strconv.Quote(s), nil
	case "url":
		if undo {
			return url.QueryUnescape(s)
		}
		return url.QueryEscape(s), nil
	case "html":
		if undo {
			return html.UnescapeString(s), nil
		}
		return html.EscapeString(s), nil
	case "regex":
		if !undo {
			return regexp.QuoteMeta(s), nil
		}
		var b strings.Builder
		for i := 0; i < len(s); i++ {
			if s[i] == '\\' {
				i++
				if i == len(s) {
					return "", invalid
				}
			}
			b.WriteByte(s[i])
		}
		v := b.String()
		if regexp.QuoteMeta(v) == s {
			return v, nil
		}
	case "shell":
		const quote = "'\\''"
		if !undo {
			return "'" + strings.ReplaceAll(s, "'", quote) + "'", nil
		}
		if len(s) >= 2 && s[0] == '\'' && s[len(s)-1] == '\'' {
			v := strings.ReplaceAll(s[1:len(s)-1], quote, "'")
			if "'"+strings.ReplaceAll(v, "'", quote)+"'" == s {
				return v, nil
			}
		}
	case "base64url":
		if undo {
			b, e := base64.RawURLEncoding.DecodeString(s)
			return string(b), e
		}
		return base64.RawURLEncoding.EncodeToString([]byte(s)), nil
	}
	return "", invalid
}
