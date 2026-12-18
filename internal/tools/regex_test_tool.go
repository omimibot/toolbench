package tools

import (
	"errors"
	"regexp"
	"strings"
)

type RegexInput struct{ Pattern, Flags, Input, Replacement string }

func RegexTest(q RegexInput) (M, error) {
	if len(q.Pattern) > 4096 || len(q.Flags) > 3 || strings.Trim(q.Flags, "ims") != "" || len(q.Replacement) > 4096 {
		return nil, errors.New("invalid flags or pattern/replacement too long")
	}
	if q.Flags != "" {
		q.Pattern = "(?" + q.Flags + ")" + q.Pattern
	}
	re, e := regexp.Compile(q.Pattern)
	if e != nil {
		return nil, e
	}
	if re.NumSubexp() > 64 {
		return nil, errors.New("maximum 64 capture groups")
	}
	indices := re.FindAllStringSubmatchIndex(q.Input, 501)
	matches := []M{}
	preview := []byte{}
	last, total := 0, 0
	for _, idx := range indices[:min(len(indices), 500)] {
		groups := []M{}
		for i, name := range re.SubexpNames() {
			a, b := idx[2*i], idx[2*i+1]
			v := ""
			if a >= 0 {
				v = q.Input[a:b]
			}
			total += len(v) + len(name)
			if total > 4<<20 {
				return nil, errors.New("captures too large")
			}
			groups = append(groups, M{"number": i, "name": name, "start": a, "end": b, "value": v})
		}
		matches = append(matches, M{"start": idx[0], "end": idx[1], "groups": groups})
		preview = append(preview, q.Input[last:idx[0]]...)
		if len(preview)+(idx[1]-idx[0])*strings.Count(q.Replacement, "$") > 8<<20 {
			return nil, errors.New("replacement preview too large")
		}
		preview = re.ExpandString(preview, q.Replacement, q.Input, idx)
		last = idx[1]
	}
	return M{"matches": matches, "truncated": len(indices) > 500, "preview": string(preview) + q.Input[last:]}, nil
}
