package tools

import (
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"reflect"
	"regexp"
	"sort"
	"strings"
	"unicode/utf8"
)

type SchemaRequest struct {
	Mode, Input string
	Schema      json.RawMessage
}

func schemaType(v any) string {
	switch n := v.(type) {
	case nil:
		return "null"
	case bool:
		return "boolean"
	case string:
		return "string"
	case float64:
		if math.Trunc(n) == n {
			return "integer"
		}
		return "number"
	case []any:
		return "array"
	default:
		return "object"
	}
}

func inferSchema(samples []any, depth int) (M, error) {
	if depth > 64 {
		return nil, errors.New("sample exceeds 64 levels")
	}
	s := M{}
	types := map[string]bool{}
	fields := map[string][]any{}
	var items []any
	objects := 0
	for _, v := range samples {
		types[schemaType(v)] = true
		switch x := v.(type) {
		case M:
			objects++
			for k, y := range x {
				fields[k] = append(fields[k], y)
			}
		case []any:
			items = append(items, x...)
		}
	}
	if types["number"] {
		delete(types, "integer")
	}
	names := []string{}
	for t := range types {
		names = append(names, t)
	}
	sort.Strings(names)
	if len(names) == 1 {
		s["type"] = names[0]
	} else if len(names) > 1 {
		s["type"] = names
	}
	if objects > 0 {
		props := M{}
		required := []string{}
		for k, values := range fields {
			sub, e := inferSchema(values, depth+1)
			if e != nil {
				return nil, e
			}
			props[k] = sub
			if len(values) == objects {
				required = append(required, k)
			}
		}
		s["properties"] = props
		if len(required) > 0 {
			sort.Strings(required)
			s["required"] = required
		}
	}
	if types["array"] {
		sub, e := inferSchema(items, depth+1)
		if e != nil {
			return nil, e
		}
		s["items"] = sub
	}
	return s, nil
}

type schemaValidator struct {
	errors   []string
	patterns map[string]*regexp.Regexp
	budget   int
}

// Check supported keywords even when the sample has no corresponding value.
func (c *schemaValidator) prepare(rule any, depth int) error {
	if depth > 64 {
		return errors.New("schema exceeds 64 levels")
	}
	if _, ok := rule.(bool); ok {
		return nil
	}
	s, ok := rule.(M)
	if !ok {
		return errors.New("expected schema object or boolean")
	}
	for key, v := range s {
		valid := true
		switch key {
		case "type":
			choices, ok := v.([]any)
			if !ok {
				choices = []any{v}
			}
			if len(choices) == 0 || len(choices) > 7 {
				return errors.New("invalid schema type list")
			}
			for _, name := range choices {
				switch name {
				case "object", "array", "null", "string", "number", "integer", "boolean":
				default:
					return errors.New("unknown schema type")
				}
			}
		case "enum":
			values, ok := v.([]any)
			valid = ok && len(values) > 0
		case "required":
			names, ok := v.([]any)
			valid = ok
			for _, name := range names {
				if _, ok := name.(string); !ok {
					return errors.New("expected string in required")
				}
			}
		case "properties":
			props, ok := v.(M)
			valid = ok
			for _, sub := range props {
				if e := c.prepare(sub, depth+1); e != nil {
					return e
				}
			}
		case "items", "additionalProperties":
			if e := c.prepare(v, depth+1); e != nil {
				return e
			}
		case "minimum", "maximum":
			_, valid = v.(float64)
		case "minItems", "maxItems", "minLength", "maxLength":
			n, ok := v.(float64)
			valid = ok && n >= 0 && math.Trunc(n) == n
		case "pattern":
			p, ok := v.(string)
			if !ok || len(p) > 4096 {
				return errors.New("expected pattern string up to 4096 bytes")
			}
			if c.patterns[p] == nil {
				re, e := regexp.Compile(p)
				if e != nil {
					return e
				}
				c.patterns[p] = re
			}
		}
		if !valid {
			return fmt.Errorf("invalid schema keyword %s", key)
		}
	}
	return nil
}

func (c *schemaValidator) check(v, rule any, path string, depth int) error {
	c.budget -= len(path) + 1
	if depth > 64 || c.budget < 0 || len(c.errors) >= 1000 {
		return errors.New("schema validation limit exceeded")
	}
	fail := func(msg string) { c.errors = append(c.errors, path+": "+msg) }
	if yes, ok := rule.(bool); ok {
		if !yes {
			fail("value forbidden")
		}
		return nil
	}
	s, ok := rule.(M)
	if !ok {
		return fmt.Errorf("%s: expected schema object or boolean", path)
	}
	if t, exists := s["type"]; exists {
		choices, ok := t.([]any)
		if !ok {
			choices = []any{t}
		}
		actual := schemaType(v)
		match := false
		for _, name := range choices {
			if name == actual || name == "number" && actual == "integer" {
				match = true
			}
		}
		if !match {
			fail(fmt.Sprintf("expected %v, got %s", t, actual))
			return nil
		}
	}
	if fixed, ok := s["const"]; ok && !reflect.DeepEqual(v, fixed) {
		fail("does not match const")
	}
	if options, ok := s["enum"].([]any); ok {
		c.budget -= len(options)
		found := false
		for _, o := range options {
			if reflect.DeepEqual(v, o) {
				found = true
				break
			}
		}
		if !found {
			fail("not in enum")
		}
	}
	bounds := func(n float64, low, high string) {
		if m, ok := s[low].(float64); ok && n < m {
			fail(fmt.Sprintf("%s is %v", low, m))
		}
		if m, ok := s[high].(float64); ok && n > m {
			fail(fmt.Sprintf("%s is %v", high, m))
		}
	}
	switch x := v.(type) {
	case float64:
		bounds(x, "minimum", "maximum")
	case string:
		bounds(float64(utf8.RuneCountInString(x)), "minLength", "maxLength")
		if p, ok := s["pattern"].(string); ok {
			if !c.patterns[p].MatchString(x) {
				fail("pattern mismatch")
			}
		}
	case []any:
		bounds(float64(len(x)), "minItems", "maxItems")
		if sub, ok := s["items"]; ok {
			for i, y := range x {
				if e := c.check(y, sub, fmt.Sprintf("%s[%d]", path, i), depth+1); e != nil {
					return e
				}
			}
		}
	case M:
		req, _ := s["required"].([]any)
		for _, key := range req {
			k := key.(string)
			c.budget -= len(path) + len(k) + 1
			if len(c.errors) >= 1000 || c.budget < 0 {
				return errors.New("schema validation limit exceeded")
			}
			if _, ok := x[k]; !ok {
				c.errors = append(c.errors, childPath(path, k)+": required")
			}
		}
		props, _ := s["properties"].(M)
		for k, y := range x {
			sub, exists := props[k]
			if !exists {
				sub, exists = s["additionalProperties"]
			}
			if exists {
				if e := c.check(y, sub, childPath(path, k), depth+1); e != nil {
					return e
				}
			}
		}
	}
	return nil
}

func JSONSchema(q SchemaRequest) (M, error) {
	var sample any
	if e := json.Unmarshal([]byte(q.Input), &sample); e != nil {
		return nil, e
	}
	switch q.Mode {
	case "infer":
		s, e := inferSchema([]any{sample}, 0)
		if e != nil {
			return nil, e
		}
		s["$schema"] = "https://json-schema.org/draft/2020-12/schema"
		return M{"schema": s}, nil
	case "validate":
		raw := strings.TrimSpace(string(q.Schema))
		if strings.HasPrefix(raw, "\"") {
			if e := json.Unmarshal(q.Schema, &raw); e != nil {
				return nil, e
			}
		}
		var rule any
		if e := json.Unmarshal([]byte(raw), &rule); e != nil {
			return nil, e
		}
		c := schemaValidator{[]string{}, map[string]*regexp.Regexp{}, 8 << 20}
		if e := c.prepare(rule, 0); e != nil {
			return nil, e
		}
		if e := c.check(sample, rule, "$", 0); e != nil {
			return nil, e
		}
		sort.Strings(c.errors)
		return M{"valid": len(c.errors) == 0, "errors": c.errors}, nil
	}
	return nil, errors.New("choose infer or validate")
}
