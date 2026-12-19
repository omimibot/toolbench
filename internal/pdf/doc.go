package pdf

import (
	"bytes"
	"errors"
	"fmt"
	"regexp"
	"strings"
)

type Document struct {
	Input, Mode string
	Page        string `json:"page_size"`
	Margin      int    `json:"margin_pt"`
}

var listItem = regexp.MustCompile(`^([-+*]|[0-9]{1,8}[.)]) +`)
var pdfEscape = strings.NewReplacer("\\", "\\\\", "(", "\\(", ")", "\\)")

func printable(s string) string {
	var b strings.Builder
	for _, r := range s {
		switch {
		case r == '\t':
			b.WriteString("    ")
		case r >= 32 && r <= 126 || r >= 160 && r <= 255:
			b.WriteByte(byte(r))
		case r == '—' || r == '–':
			b.WriteByte('-')
		case r == '’':
			b.WriteByte(39)
		default:
			b.WriteByte('?')
		}
	}
	return b.String()
}

// Bound glyph advances in thousandths of an em for the built-in fonts.
func wrapAt(s string, font, size, width int) int {
	used, last := 0, 0
	for i := 0; i < len(s); i++ {
		n := 1000
		switch {
		case font == 3:
			n = 600
		case s[i] == ' ':
			n = 278
		case s[i] >= 'a' && s[i] <= 'z' && s[i] != 'm' && s[i] != 'w', s[i] >= '0' && s[i] <= '9':
			n = 620
		case s[i] >= 'A' && s[i] <= 'Z' && s[i] != 'W' && s[i] != 'M':
			n = 800
		}
		if used+n*size > width*1000 {
			if last > 0 && font != 3 {
				return last
			}
			return i
		}
		used += n * size
		if s[i] == ' ' {
			last = i + 1
		}
	}
	return len(s)
}

func TextPDF(q Document) ([]byte, error) {
	if len(q.Input) > 1<<20 || strings.TrimSpace(q.Input) == "" || q.Margin < 0 || q.Margin > 144 || q.Page != "" && q.Page != "a4" && q.Page != "letter" || q.Mode != "" && q.Mode != "markdown" && q.Mode != "text" {
		return nil, errors.New("check text (1 MiB max), mode, page and margins")
	}
	width, height := 595, 842
	if q.Page == "letter" {
		width, height = 612, 792
	}
	pages := []*bytes.Buffer{{}}
	y := height - q.Margin
	code := false
	for rest, more := q.Input, true; more; {
		var raw string
		raw, rest, more = strings.Cut(rest, "\n")
		line := printable(strings.TrimSuffix(raw, "\r"))
		font, size, indent := 1, 11, 0
		rule := false
		if q.Mode != "text" {
			if strings.HasPrefix(strings.TrimSpace(line), "```") {
				code = !code
				continue
			}
			switch {
			case code:
				font, size = 3, 10
			case line == "---" || line == "***" || line == "___":
				rule = true
			case listItem.MatchString(line):
				indent = 14
				if strings.ContainsAny(line[:1], "*+-") {
					line = "\x95" + line[1:]
				}
			default:
				for level := 1; level <= 3; level++ {
					if strings.HasPrefix(line, strings.Repeat("#", level)+" ") {
						font, size = 2, 26-level*4
						line = line[level+1:]
						break
					}
				}
			}
		}
		for {
			if y-size < max(38, q.Margin) {
				if len(pages) >= 500 {
					return nil, errors.New("document exceeds 500 pages")
				}
				pages = append(pages, new(bytes.Buffer))
				y = height - q.Margin
			}
			y -= size
			p := pages[len(pages)-1]
			x := q.Margin + indent
			n := wrapAt(line, font, size, width-q.Margin-x)
			if rule {
				fmt.Fprintf(p, "%d %d m %d %d l S\n", x, y, width-q.Margin, y)
			} else if n > 0 {
				fmt.Fprintf(p, "BT /F%d %d Tf %d %d Td (%s) Tj ET\n", font, size, x, y, pdfEscape.Replace(line[:n]))
			}
			y -= 5
			line = line[n:]
			if len(line) == 0 {
				break
			}
			if indent != 0 {
				indent = 28
			}
		}
	}
	w := writer{offsets: make([]int, 6+len(pages))}
	w.print("%%PDF-1.4\n")
	w.obj(1)
	w.print("<< /Type /Catalog /Pages 2 0 R >>\nendobj\n")
	w.obj(2)
	w.print("<< /Type /Pages /Count %d /Kids [", len(pages))
	for i := range pages {
		w.print("%d 0 R ", 6+i)
	}
	w.print("] >>\nendobj\n")
	for i, f := range []string{"Helvetica", "Helvetica-Bold", "Courier"} {
		w.obj(i + 3)
		w.print("<< /Type /Font /Subtype /Type1 /BaseFont /%s /Encoding /WinAnsiEncoding >>\nendobj\n", f)
	}
	for i, p := range pages {
		fmt.Fprintf(p, "BT /F1 9 Tf %d 19 Td (Page %d / %d) Tj ET\n", width/2-22, i+1, len(pages))
		id := w.next()
		w.stream(id, "", p.Bytes())
		w.obj(i + 6)
		w.print("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents %d 0 R >>\nendobj\n", width, height, id)
	}
	return w.finish(), nil
}
