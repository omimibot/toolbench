package tools

import (
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"math/rand/v2"
	"net/netip"
	"regexp"
	"strings"
	"time"
	"unicode"
)

var patterns = map[string]*regexp.Regexp{
	"emails":   regexp.MustCompile(`[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}`),
	"urls":     regexp.MustCompile(`(?i)\b(?:https?://|ftp://|www\.)[^\s<>"']+`),
	"hashtags": regexp.MustCompile(`#[\pL\pN_]+`),
	"mentions": regexp.MustCompile(`@[\pL\pN_]+`),
	"phones":   regexp.MustCompile(`\+?\(?[0-9][0-9() -]{5,26}[0-9]`),
}
var ipToken = regexp.MustCompile(`[0-9a-fA-F:.]+`)

func Entities(q Source) (M, error) {
	groups := map[string][]string{"ipv4": {}, "ipv6": {}}
	seen := map[string]bool{}
	add := func(group, v string) {
		if !seen[group+":"+v] {
			groups[group] = append(groups[group], v)
			seen[group+":"+v] = true
		}
	}
	for group, re := range patterns {
		groups[group] = []string{}
		for _, m := range re.FindAllStringIndex(q.Input, -1) {
			v := q.Input[m[0]:m[1]]
			switch group {
			case "mentions", "hashtags":
				if m[0] > 0 && strings.ContainsRune("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.+-", rune(q.Input[m[0]-1])) {
					continue
				}
			case "urls":
				v = strings.TrimRight(v, ".,!?:;)]}")
			case "phones":
				digits := 0
				for _, r := range v {
					if unicode.IsDigit(r) {
						digits++
					}
				}
				if digits < 7 || digits > 15 || len(v) == 10 && v[4] == '-' && v[7] == '-' {
					continue
				}
			}
			add(group, v)
		}
	}
	for _, v := range ipToken.FindAllString(q.Input, -1) {
		if !strings.ContainsAny(v, ".:") {
			continue
		}
		v = strings.Trim(v, ".")
		if a, err := netip.ParseAddrPort(v); err == nil {
			v = a.Addr().String()
		}
		if a, err := netip.ParseAddr(v); err == nil {
			if a.Is4() {
				add("ipv4", a.String())
			} else {
				add("ipv6", a.String())
			}
		}
	}
	counts := map[string]int{}
	for k, g := range groups {
		counts[k] = len(g)
	}
	return M{"entities": groups, "counts": counts}, nil
}

type MockRequest struct {
	Mode, Input, Format string
	Count               int
}

func Mock(q MockRequest) (M, error) {
	switch q.Mode {
	case "slug":
		parts := strings.FieldsFunc(strings.ToLower(q.Input), func(r rune) bool { return !unicode.IsLetter(r) && !unicode.IsNumber(r) })
		return M{"output": strings.Join(parts, "-")}, nil
	case "lorem":
		if q.Count < 1 || q.Count > 20 {
			return nil, errors.New("choose 1–20 paragraphs")
		}
		sentences := []string{"Lorem ipsum dolor sit amet, consectetur adipiscing elit.", "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.", "Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris.", "Duis aute irure dolor in reprehenderit in voluptate velit esse.", "Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt."}
		var paragraphs []string
		for i := 0; i < q.Count; i++ {
			var lines []string
			for j := 0; j < 4; j++ {
				lines = append(lines, sentences[(i+j)%len(sentences)])
			}
			paragraphs = append(paragraphs, strings.Join(lines, " "))
		}
		return M{"output": strings.Join(paragraphs, "\n\n")}, nil
	case "dataset":
		if q.Count < 1 || q.Count > 200 || q.Format != "" && q.Format != "json" && q.Format != "csv" {
			return nil, errors.New("choose JSON or CSV and 1–200 rows")
		}
		keys := strings.Fields("id uuid name email role active amount created_at")
		rows := make([]M, q.Count)
		pick := func(values ...string) string { return values[rand.IntN(len(values))] }
		for i := range rows {
			id, err := randomID("uuidv4")
			if err != nil {
				return nil, err
			}
			name := pick("Ana", "Sam", "Kai", "Mira", "Alex", "Jo") + " " + pick("Chen", "Rao", "Lee", "Miller", "Silva")
			rows[i] = M{"id": i + 1, "uuid": id, "name": name, "email": fmt.Sprintf("user%d@example.com", i+1), "role": pick("viewer", "editor", "admin"), "active": rand.IntN(2) == 1, "amount": float64(rand.IntN(100000)) / 100, "created_at": time.Now().UTC().AddDate(0, 0, -rand.IntN(365)).Format(time.RFC3339)}
		}
		if q.Format == "csv" {
			var b strings.Builder
			w := csv.NewWriter(&b)
			w.Write(keys)
			for _, r := range rows {
				var fields []string
				for _, k := range keys {
					fields = append(fields, fmt.Sprint(r[k]))
				}
				w.Write(fields)
			}
			w.Flush()
			return M{"output": b.String()}, w.Error()
		}
		b, err := json.MarshalIndent(rows, "", "  ")
		return M{"output": string(b)}, err
	}
	return nil, errors.New("unknown generator")
}
