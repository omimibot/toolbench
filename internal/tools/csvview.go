package tools

import (
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"slices"
	"sort"
	"strconv"
	"strings"
)

type CSVRequest struct {
	Input, Delimiter, Search, Order, Export string
	SearchColumn                            string `json:"search_column"`
	SortColumn                              string `json:"sort_column"`
}

func csvNumber(s string) (float64, bool) {
	n, e := strconv.ParseFloat(strings.TrimSpace(s), 64)
	return n, e == nil && !math.IsInf(n, 0) && !math.IsNaN(n)
}
func CSVExplore(q CSVRequest) (M, error) {
	input := strings.TrimPrefix(q.Input, "\ufeff")
	reader := func(d rune) *csv.Reader { r := csv.NewReader(strings.NewReader(input)); r.Comma = d; return r }
	delim := map[string]rune{"comma": ',', "tab": '\t', "semicolon": ';', "pipe": '|'}[q.Delimiter]
	if q.Delimiter == "" || q.Delimiter == "auto" {
		// Prefer a consistent multi-column sample over punctuation in a header.
		best := 0
		for _, d := range ",\t;|" {
			probe := reader(d)
			h, e := probe.Read()
			if e != nil {
				continue
			}
			score := len(h)
			if len(h) > 1 {
				for i := 0; i < 8; i++ {
					if _, e := probe.Read(); e != nil {
						break
					}
					score += 257
				}
			}
			if score > best {
				best = score
				delim = d
			}
		}
	} else if len(q.Delimiter) == 1 && strings.Contains(",\t;|", q.Delimiter) {
		delim = rune(q.Delimiter[0])
	}
	if delim == 0 {
		return nil, errors.New("invalid delimiter or header")
	}
	r := reader(delim)
	h, e := r.Read()
	if e != nil || len(h) > 256 {
		return nil, errors.New("expected a header with 1–256 columns")
	}
	index := map[string]int{"": -1}
	for i, k := range h {
		if _, exists := index[k]; exists || len(k) > 256 {
			return nil, errors.New("use unique, non-empty headers up to 256 bytes")
		}
		index[k] = i
	}
	scope, ok := index[q.SearchColumn]
	col, found := index[q.SortColumn]
	if !ok || !found {
		return nil, errors.New("unknown column")
	}
	if q.Order != "" && q.Order != "asc" && q.Order != "desc" {
		return nil, errors.New("invalid order")
	}
	rows := [][]string{}
	needle := strings.ToLower(q.Search)
	total := 0
	for total < 5000 {
		row, e := r.Read()
		if e == io.EOF {
			break
		}
		if e != nil {
			return nil, e
		}
		total++
		for i, s := range row {
			if (scope < 0 || scope == i) && (needle == "" || strings.Contains(strings.ToLower(s), needle)) {
				rows = append(rows, row)
				break
			}
		}
	}
	if col >= 0 {
		sort.SliceStable(rows, func(i, j int) bool {
			a, b := rows[i][col], rows[j][col]
			if a == "" || b == "" {
				return a != ""
			}
			if q.Order == "desc" {
				a, b = b, a
			}
			x, n := csvNumber(a)
			y, m := csvNumber(b)
			if n && m {
				return x < y
			}
			if n != m {
				return n
			}
			return a < b
		})
	}
	stats := []M{}
	for i, k := range h {
		seen := map[string]bool{}
		count, num := 0, 0
		var lo, hi, sum float64
		for _, row := range rows {
			s := row[i]
			if s == "" {
				continue
			}
			seen[s] = true
			count++
			if v, ok := csvNumber(s); ok {
				if num == 0 || v < lo {
					lo = v
				}
				if num == 0 || v > hi {
					hi = v
				}
				num++
				sum += v
			}
		}
		st := M{"column": k, "non_empty": count, "unique": len(seen), "numeric": num}
		if math.IsInf(sum, 0) {
			return nil, errors.New("numeric sum overflow")
		}
		if num > 0 {
			st["min"], st["max"], st["sum"], st["mean"] = lo, hi, sum, sum/float64(num)
		}
		stats = append(stats, st)
	}
	out := M{"columns": h, "rows": slices.Clone(rows[:min(len(rows), 200)]), "stats": stats, "total": total, "matched": len(rows), "delimiter": string(delim), "truncated": r.InputOffset() < int64(len(input))}
	var b strings.Builder
	switch q.Export {
	case "":
		return out, nil
	case "csv":
		w := csv.NewWriter(&b)
		w.Write(h)
		if e := w.WriteAll(rows); e != nil {
			return nil, e
		}
	case "json":
		b.WriteByte('[')
		for i, row := range rows {
			obj := M{}
			for j, k := range h {
				obj[k] = row[j]
			}
			data, _ := json.Marshal(obj)
			if i > 0 {
				b.WriteString(",\n")
			}
			b.Write(data)
			if b.Len() > 16<<20 {
				return nil, errors.New("JSON export exceeds 16 MiB")
			}
		}
		b.WriteByte(']')
	case "markdown":
		escape := strings.NewReplacer("\\", "\\\\", "|", "\\|", "\n", "<br>")
		write := func(row []string) { fmt.Fprintf(&b, "| %s |\n", escapeRow(row, escape)) }
		write(h)
		b.WriteString("|" + strings.Repeat(" --- |", len(h)) + "\n")
		for _, row := range rows {
			write(row)
		}
	default:
		return nil, errors.New("invalid export format")
	}
	out["export"] = b.String()
	return out, nil
}
func escapeRow(row []string, escape *strings.Replacer) string {
	cells := make([]string, len(row))
	for i, v := range row {
		cells[i] = escape.Replace(v)
	}
	return strings.Join(cells, " | ")
}
