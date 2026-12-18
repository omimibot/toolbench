package tools

import (
	"errors"
	"fmt"
	"html"
	"math/big"
	"net/url"
	"regexp"
	"sort"
	"strings"
	"unicode"
	"unicode/utf8"
)

var inlineMD = regexp.MustCompile("`[^`]+`|" + `\[[^\]]+\]\([^\s)]+\)|\*\*[^*]+\*\*|__[^_]+__|\*[^*]+\*|_[^_]+_`)

func inline(s string) string {
	var out strings.Builder
	pos := 0
	for _, idx := range inlineMD.FindAllStringIndex(s, -1) {
		out.WriteString(html.EscapeString(s[pos:idx[0]]))
		v := s[idx[0]:idx[1]]
		pos = idx[1]
		switch v[0] {
		case '[':
			label, link, _ := strings.Cut(v[1:len(v)-1], "](")
			u, e := url.Parse(link)
			if e == nil && u.Hostname() != "" && (u.Scheme == "http" || u.Scheme == "https") {
				fmt.Fprintf(&out, `<a href="%s" rel="noopener noreferrer">%s</a>`, html.EscapeString(link), html.EscapeString(label))
			} else {
				out.WriteString(html.EscapeString(label))
			}
		default:
			tag, n := "em", 1
			if v[0] == '`' {
				tag = "code"
			} else if v[0] == v[1] {
				tag = "strong"
				n = 2
			}
			fmt.Fprintf(&out, "<%s>%s</%s>", tag, html.EscapeString(v[n:len(v)-n]), tag)
		}
	}
	out.WriteString(html.EscapeString(s[pos:]))
	return out.String()
}

var mdBlock = regexp.MustCompile(`^(#{1,6} |[-*+] |[0-9]+\. |>|---+$|\*\*\*+$|___+$)`)
var mdDivider = regexp.MustCompile(`^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?$`)

func Markdown(q Source) (M, error) {
	var out strings.Builder
	lines := strings.Split(strings.ReplaceAll(q.Input, "\r\n", "\n"), "\n")
	active := ""
	block := func(tag string) {
		if active == tag {
			return
		}
		if active != "" {
			out.WriteString("</" + active + ">")
		}
		active = tag
		if tag != "" {
			out.WriteString("<" + tag + ">")
		}
	}
	for i := 0; i < len(lines); i++ {
		s := strings.TrimSpace(lines[i])
		prefix := mdBlock.FindString(s)
		switch {
		case s == "":
			block("")
		case strings.HasPrefix(s, "```"):
			block("")
			out.WriteString("<pre><code>")
			for i++; i < len(lines) && !strings.HasPrefix(strings.TrimSpace(lines[i]), "```"); i++ {
				out.WriteString(html.EscapeString(lines[i]) + "\n")
			}
			out.WriteString("</code></pre>")
		case strings.Contains(s, "|") && i+1 < len(lines) && mdDivider.MatchString(strings.TrimSpace(lines[i+1])):
			block("")
			out.WriteString("<table>")
			row := func(v, tag string) {
				out.WriteString("<tr>")
				for _, cell := range strings.Split(strings.Trim(strings.TrimSpace(v), "|"), "|") {
					out.WriteString("<" + tag + ">" + inline(strings.TrimSpace(cell)) + "</" + tag + ">")
				}
				out.WriteString("</tr>")
			}
			row(s, "th")
			i++
			for i+1 < len(lines) && strings.Contains(lines[i+1], "|") {
				i++
				row(lines[i], "td")
			}
			out.WriteString("</table>")
		case prefix == "":
			if active == "p" {
				out.WriteByte(' ')
			}
			block("p")
			out.WriteString(inline(s))
		case prefix[0] == '#':
			block("")
			n := len(prefix) - 1
			fmt.Fprintf(&out, "<h%d>%s</h%d>", n, inline(s[len(prefix):]), n)
		case prefix == ">":
			block("blockquote")
			out.WriteString(inline(strings.TrimSpace(s[1:])) + "\n")
		case prefix == s:
			block("")
			out.WriteString("<hr>")
		default:
			if strings.ContainsRune("-*+", rune(prefix[0])) {
				block("ul")
			} else {
				block("ol")
			}
			out.WriteString("<li>" + inline(s[len(prefix):]) + "</li>")
		}
	}
	block("")
	return M{"html": out.String()}, nil
}

var wordBoundary = regexp.MustCompile(`([\p{Ll}0-9])(\p{Lu})`)
var acronymBoundary = regexp.MustCompile(`(\p{Lu})(\p{Lu}\p{Ll})`)

type TextInput struct {
	Input, Mode string
	Base        int
}

func TextStudio(q TextInput) (M, error) {
	s := q.Input
	lines := strings.Split(strings.ReplaceAll(s, "\r\n", "\n"), "\n")
	count := len(lines)
	if s == "" || strings.HasSuffix(s, "\n") {
		count--
	}
	out := M{"words": len(strings.Fields(s)), "characters": utf8.RuneCountInString(s), "bytes": len(s), "lines": count}
	switch q.Mode {
	case "", "stats":
	case "upper":
		s = strings.ToUpper(s)
	case "lower":
		s = strings.ToLower(s)
	case "sort", "unique", "reverse", "trim":
		if strings.HasSuffix(s, "\n") {
			lines = lines[:len(lines)-1]
		}
		switch q.Mode {
		case "sort":
			sort.Strings(lines)
		case "unique":
			seen := map[string]bool{}
			unique := lines[:0]
			for _, v := range lines {
				if !seen[v] {
					unique = append(unique, v)
					seen[v] = true
				}
			}
			lines = unique
		case "reverse":
			for i, j := 0, len(lines)-1; i < j; i, j = i+1, j-1 {
				lines[i], lines[j] = lines[j], lines[i]
			}
		case "trim":
			for i, v := range lines {
				lines[i] = strings.TrimSpace(v)
			}
		}
		s = strings.Join(lines, "\n")
	case "base":
		if q.Base != 2 && q.Base != 8 && q.Base != 10 && q.Base != 16 {
			return nil, errors.New("invalid base")
		}
		v := strings.TrimSpace(s)
		if len(v) > 4096 {
			return nil, errors.New("number too long")
		}
		n, ok := new(big.Int).SetString(v, q.Base)
		if !ok {
			return nil, errors.New("invalid integer for selected base")
		}
		out["binary"] = n.Text(2)
		out["octal"] = n.Text(8)
		out["decimal"] = n.Text(10)
		out["hex"] = n.Text(16)
		s = fmt.Sprintf("Binary   %b\nOctal    %o\nDecimal  %d\nHex      %x", n, n, n, n)
	case "camel", "pascal", "snake", "screaming", "kebab", "title":
		s = acronymBoundary.ReplaceAllString(s, "$1 $2")
		s = wordBoundary.ReplaceAllString(s, "$1 $2")
		words := strings.FieldsFunc(strings.ToLower(s), func(r rune) bool { return !unicode.IsLetter(r) && !unicode.IsNumber(r) })
		sep := ""
		switch q.Mode {
		case "snake", "screaming":
			sep = "_"
		case "kebab":
			sep = "-"
		default:
			if q.Mode == "title" {
				sep = " "
			}
			for i, w := range words {
				if i == 0 && q.Mode == "camel" {
					continue
				}
				r, n := utf8.DecodeRuneInString(w)
				words[i] = string(unicode.ToTitle(r)) + w[n:]
			}
		}
		s = strings.Join(words, sep)
		if q.Mode == "screaming" {
			s = strings.ToUpper(s)
		}
	default:
		return nil, errors.New("unknown transform")
	}
	out["output"] = s
	return out, nil
}
