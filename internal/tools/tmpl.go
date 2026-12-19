package tools

import (
	"encoding/json"
	"errors"
	"fmt"
	"regexp"
	"strings"
)

type TemplateRequest struct {
	Template, Data string
	Strict         bool
}

var templateToken = regexp.MustCompile(`\{\{\s*([\w-]+(?:\.[\w-]+)*)\s*\}\}|\$\{([\w-]+(?:\.[\w-]+)*)\}`)

func Template(q TemplateRequest) (M, error) {
	data := map[string]any{}
	if strings.HasPrefix(strings.TrimSpace(q.Data), "{") {
		dec := json.NewDecoder(strings.NewReader(q.Data))
		dec.UseNumber()
		if !json.Valid([]byte(q.Data)) || dec.Decode(&data) != nil {
			return nil, errors.New("invalid JSON object")
		}
	} else {
		for i, line := range strings.Split(q.Data, "\n") {
			line = strings.TrimSpace(line)
			if line == "" || strings.HasPrefix(line, "#") {
				continue
			}
			key, value, ok := strings.Cut(strings.TrimPrefix(line, "export "), "=")
			key = strings.TrimSpace(key)
			value = strings.TrimSpace(value)
			if !ok || !envKey.MatchString(key) {
				return nil, fmt.Errorf("invalid assignment on line %d", i+1)
			}
			if len(value) >= 2 && (value[0] == '"' || value[0] == '\'') && value[0] == value[len(value)-1] {
				value = value[1 : len(value)-1]
			}
			data[key] = value
		}
	}
	missing := []string{}
	seen := map[string]bool{}
	count, last := 0, 0
	var out strings.Builder
	for _, m := range templateToken.FindAllStringIndex(q.Template, -1) {
		token := q.Template[m[0]:m[1]]
		key := strings.TrimSpace(strings.Trim(token, "${}"))
		var value any = data
		var ok bool
		for _, part := range strings.Split(key, ".") {
			obj, _ := value.(map[string]any)
			value, ok = obj[part]
			if !ok {
				break
			}
		}
		out.WriteString(q.Template[last:m[0]])
		if !ok {
			if !seen[key] {
				missing = append(missing, key)
				seen[key] = true
			}
			out.WriteString(token)
		} else {
			s, isString := value.(string)
			if !isString {
				encoded, e := json.Marshal(value)
				if e != nil {
					return nil, e
				}
				s = string(encoded)
			}
			out.WriteString(s)
			count++
		}
		if out.Len() > 4<<20 {
			return nil, errors.New("rendered output exceeds 4 MiB")
		}
		last = m[1]
	}
	if q.Strict && len(missing) > 0 {
		return nil, errors.New("missing keys: " + strings.Join(missing, ", "))
	}
	out.WriteString(q.Template[last:])
	if out.Len() > 4<<20 {
		return nil, errors.New("rendered output exceeds 4 MiB")
	}
	return M{"output": out.String(), "replaced_count": count, "missing_keys": missing}, nil
}
