package tools

import (
	"errors"
	"regexp"
	"strings"
)

type SQLInput struct{ Input, Mode, Dialect, Case string }

type sqlToken struct {
	text                string
	word, line, comment bool
}

var dollarQuote = regexp.MustCompile(`^\$(?:[a-zA-Z_]\w*)?\$`)

func sqlWord(c byte) bool {
	return c > 127 || c == '_' || c == '$' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9'
}

func lexSQL(s, dialect string) ([]sqlToken, error) {
	var tokens []sqlToken
	bad := errors.New("unterminated SQL literal or comment")
	for len(s) > 0 {
		c := s[0]
		n := 1
		t := sqlToken{}
		prefixed := len(s) > 1 && s[1] == '\'' && strings.ContainsRune("eEnNxXbB", rune(c))
		switch {
		case strings.ContainsRune(" \t\r\n", rune(c)):
			s = s[1:]
			continue
		case strings.HasPrefix(s, "--") || c == '#' && dialect == "mysql":
			t.line = true
			t.comment = true
			n = strings.IndexByte(s, '\n')
			if n < 0 {
				n = len(s)
			}
		case strings.HasPrefix(s, "/*"):
			t.comment = true
			n = 2
			for depth := 1; depth > 0; {
				if n >= len(s) {
					return nil, bad
				}
				if strings.HasPrefix(s[n:], "*/") {
					depth--
					n += 2
				} else if dialect == "postgresql" && strings.HasPrefix(s[n:], "/*") {
					depth++
					n += 2
				} else {
					n++
				}
			}
		case c == '$' && dollarQuote.MatchString(s):
			tag := dollarQuote.FindString(s)
			end := strings.Index(s[len(tag):], tag)
			if end < 0 {
				return nil, bad
			}
			n = end + 2*len(tag)
		case (c == ':' || c == '@') && len(s) > 1 && sqlWord(s[1]):
			for n < len(s) && sqlWord(s[n]) {
				n++
			}
		case prefixed || c == '\'' || c == '"' || c == '`' || c == '[' && dialect == "sqlite":
			escape := dialect == "mysql" || c == 'e' || c == 'E'
			if prefixed {
				n++
				c = '\''
			}
			end := c
			if c == '[' {
				end = ']'
			}
			for {
				if n >= len(s) {
					return nil, bad
				}
				v := s[n]
				n++
				if v == '\\' && escape {
					n++
					continue
				}
				if v == end {
					if n < len(s) && s[n] == end {
						n++
						continue
					}
					break
				}
			}
		case sqlWord(c):
			t.word = true
			for n < len(s) && sqlWord(s[n]) {
				n++
			}
		case strings.ContainsRune("=<>!|:+-*/%&~^?", rune(c)):
			for n < len(s) && strings.ContainsRune("=<>!|:+-*/%&~^?", rune(s[n])) && !strings.HasPrefix(s[n:], "/*") && !strings.HasPrefix(s[n:], "--") {
				n++
			}
		}
		t.text = s[:n]
		tokens = append(tokens, t)
		s = s[n:]
	}
	return tokens, nil
}

func SQL(q SQLInput) (M, error) {
	tokens, e := lexSQL(q.Input, strings.ToLower(q.Dialect))
	if e != nil {
		return nil, e
	}
	const clauses = " SELECT FROM WHERE JOIN LEFT RIGHT FULL INNER CROSS GROUP ORDER HAVING LIMIT OFFSET INSERT UPDATE DELETE CREATE WITH SET VALUES RETURNING UNION ON AND OR "
	const words = clauses + " BY AS INTO OUTER ALL DISTINCT ASC DESC TABLE INDEX VIEW DROP ALTER PRIMARY KEY DEFAULT NULL NOT IN IS LIKE BETWEEN EXISTS CASE WHEN THEN ELSE END TRUE FALSE RECURSIVE IF UNIQUE REFERENCES COUNT SUM MAX MIN AVG OVER PARTITION FETCH FIRST ONLY CONFLICT DO NOTHING CAST "
	var out strings.Builder
	depth := 0
	subquery := map[int]bool{}
	prev := ""
	line := false
	minify := q.Mode == "minify"
	for _, t := range tokens {
		v := t.text
		key := v
		if t.word {
			key = strings.ToUpper(v)
			if strings.Contains(words, " "+key+" ") {
				v = key
				if q.Case == "lower" {
					v = strings.ToLower(v)
				}
			}
		}
		closeQuery := v == ")" && subquery[depth]
		if v == ")" && depth > 0 {
			delete(subquery, depth)
			depth--
		}
		if prev == "(" && (key == "SELECT" || key == "WITH") {
			subquery[depth] = true
		}
		join := key == "JOIN" && strings.Contains(" LEFT RIGHT INNER OUTER FULL CROSS ", " "+prev+" ")
		br := line || !minify && (closeQuery || prev == ";" || t.comment || t.word && strings.Contains(clauses, " "+key+" ") && !join && !(key == "FROM" && prev == "DELETE") && !(key == "UPDATE" && prev == "DO"))
		if out.Len() > 0 {
			if br {
				out.WriteByte('\n')
				if !minify {
					indent := depth
					if key == "AND" || key == "OR" || key == "ON" {
						indent++
					}
					out.WriteString(strings.Repeat("  ", min(indent, 32)))
				}
			} else if minify && (compactOperator(v) || compactOperator(prev)) && !t.comment && !strings.HasPrefix(prev, "/*") {
				// Simple operators can be adjacent to operands.
			} else if v != "," && v != ";" && v != ")" && v != "." && prev != "." && prev != "(" && prev != "::" && v != "::" && !(v == "(" && strings.Contains(" COUNT SUM MAX MIN AVG ", " "+prev+" ")) {
				out.WriteByte(' ')
			}
		}
		out.WriteString(v)
		if v == "(" {
			depth++
		}
		prev = key
		line = t.line
	}
	return M{"output": out.String()}, nil
}

func compactOperator(s string) bool {
	switch s {
	case "=", "<>", "<=", ">=", "!=", "<", ">", ",":
		return true
	}
	return false
}
