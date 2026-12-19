package tools

import (
	"encoding/json"
	"errors"
	"fmt"
	"go/format"
	"regexp"
	"sort"
	"strconv"
	"strings"
)

type TypeGenRequest struct{ Input, Root, Language string }

type inferred struct {
	kind, name         string
	optional, nullable bool
	item               *inferred
	keys               []string
	fields             map[string]*inferred
}

var nameParts = regexp.MustCompile("[A-Z]+[a-z]*|[a-z]+|[0-9]+")

func identifier(key string, snake bool) string {
	parts := nameParts.FindAllString(key, -1)
	if len(parts) == 0 {
		return "Field"
	}
	for i, p := range parts {
		if snake {
			parts[i] = strings.ToLower(p)
		} else {
			parts[i] = strings.ToUpper(p[:1]) + p[1:]
		}
	}
	sep := ""
	if snake {
		sep = "_"
	}
	s := strings.Join(parts, sep)
	if s[0] <= '9' {
		if snake {
			return "field_" + s
		}
		return "Field" + s
	}
	return s
}

type names map[string]int

func (n names) unique(base string) string {
	s := base
	for n[s] != 0 {
		n[base]++
		s = base + strconv.Itoa(n[base])
	}
	n[s] = 1
	return s
}

// Group values by property across every sample before descending. A shorter
// group indicates a missing field, independently of explicit nulls.
func infer(samples []any, name string, used names, depth int) (*inferred, error) {
	if depth > 64 {
		return nil, errors.New("JSON nesting exceeds 64 levels")
	}
	t := &inferred{}
	groups := map[string][]any{}
	var items []any
	objects := 0
	for _, v := range samples {
		kind := ""
		switch x := v.(type) {
		case nil:
			t.nullable = true
			continue
		case bool:
			kind = "bool"
		case string:
			kind = "string"
		case json.Number:
			kind = "int"
			if _, e := x.Int64(); e != nil {
				kind = "float"
			}
		case []any:
			kind = "array"
			items = append(items, x...)
		case map[string]any:
			objects++
			kind = "object"
			for k, val := range x {
				groups[k] = append(groups[k], val)
			}
		}
		switch {
		case t.kind == "":
			t.kind = kind
		case t.kind == "int" && kind == "float" || t.kind == "float" && kind == "int":
			t.kind = "float"
		case t.kind != kind:
			t.kind = "any"
		}
	}
	switch t.kind {
	case "array":
		item, e := infer(items, name+"Item", used, depth+1)
		if e != nil {
			return nil, e
		}
		t.item = item
	case "object":
		t.name = used.unique(name)
		t.fields = map[string]*inferred{}
		for k := range groups {
			t.keys = append(t.keys, k)
		}
		sort.Strings(t.keys)
		for _, k := range t.keys {
			field, e := infer(groups[k], identifier(k, false), used, depth+1)
			if e != nil {
				return nil, e
			}
			field.optional = len(groups[k]) < objects
			t.fields[k] = field
		}
	case "":
		t.kind = "any"
	}
	return t, nil
}

var typeNames = map[string]map[string]string{
	"go":         {"int": "int64", "float": "float64", "bool": "bool", "string": "string", "any": "any", "array": "[]%s", "optional": "*%s"},
	"typescript": {"int": "number", "float": "number", "bool": "boolean", "string": "string", "any": "unknown", "array": "Array<%s>", "optional": "%s | null"},
	"rust":       {"int": "i64", "float": "f64", "bool": "bool", "string": "String", "any": "serde_json::Value", "array": "Vec<%s>", "optional": "Option<%s>"},
	"python":     {"int": "int", "float": "float", "bool": "bool", "string": "str", "any": "Any", "array": "list[%s]", "optional": "Optional[%s]"},
}

type emitter struct {
	strings.Builder
	lang string
}

func (e *emitter) render(t *inferred) string {
	types := typeNames[e.lang]
	s := types[t.kind]
	switch t.kind {
	case "array":
		s = fmt.Sprintf(s, e.render(t.item))
	case "object":
		s = t.name
		e.object(t)
	}
	if t.nullable || (t.optional && e.lang != "typescript") {
		s = fmt.Sprintf(types["optional"], s)
	}
	return s
}

var tsKey = regexp.MustCompile("^[a-zA-Z_$][a-zA-Z_$0-9]*$")

const keywords = " as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while abstract become box do final macro override priv typeof unsized virtual yield try gen and assert class def del except finally from global import is lambda nonlocal not or pass raise with "

// Rust uses braced Unicode escapes for control characters.
func rustLiteral(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		switch {
		case r == '"' || r == '\\':
			b.WriteByte('\\')
			b.WriteRune(r)
		case r < 32 || r == 127:
			fmt.Fprintf(&b, "\\u{%x}", r)
		default:
			b.WriteRune(r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

func (e *emitter) object(t *inferred) {
	var body strings.Builder
	used := names{}
	for _, key := range t.keys {
		f := t.fields[key]
		s := e.render(f)
		switch e.lang {
		case "go":
			name := identifier(key, false)
			if name == "Id" {
				name = "ID"
			}
			tag := "json:" + strconv.Quote(key)
			if strings.Contains(tag, "`") {
				tag = strconv.Quote(tag)
			} else {
				tag = "`" + tag + "`"
			}
			fmt.Fprintf(&body, "\t%s %s %s\n", used.unique(name), s, tag)
		case "typescript":
			prop := key
			if !tsKey.MatchString(prop) {
				b, _ := json.Marshal(prop)
				prop = string(b)
			}
			if f.optional || f.nullable {
				prop += "?"
			}
			fmt.Fprintf(&body, "  %s: %s;\n", prop, s)
		case "rust", "python":
			name := strings.ToLower(identifier(key, true))
			if strings.Contains(keywords, " "+name+" ") {
				name += "_"
			}
			name = used.unique(name)
			if e.lang == "rust" {
				if name != key {
					fmt.Fprintf(&body, "    #[serde(rename = %s)]\n", rustLiteral(key))
				}
				fmt.Fprintf(&body, "    pub %s: %s,\n", name, s)
			} else {
				suffix := ""
				if f.optional || f.nullable {
					suffix = " = None"
				}
				fmt.Fprintf(&body, "    %s: %s%s\n", name, s, suffix)
			}
		}
	}
	switch e.lang {
	case "go":
		fmt.Fprintf(e, "type %s struct {\n%s}\n\n", t.name, body.String())
	case "typescript":
		fmt.Fprintf(e, "export interface %s {\n%s}\n\n", t.name, body.String())
	case "rust":
		fmt.Fprintf(e, "#[derive(Debug, Clone, Serialize, Deserialize)]\npub struct %s {\n%s}\n\n", t.name, body.String())
	case "python":
		if body.Len() == 0 {
			body.WriteString("    pass\n")
		}
		fmt.Fprintf(e, "@dataclass(kw_only=True)\nclass %s:\n%s\n\n", t.name, body.String())
	}
}

func JSONTypes(q TypeGenRequest) (M, error) {
	if !json.Valid([]byte(q.Input)) {
		return nil, errors.New("expected valid JSON")
	}
	var v any
	d := json.NewDecoder(strings.NewReader(q.Input))
	d.UseNumber()
	if err := d.Decode(&v); err != nil {
		return nil, err
	}
	if strings.TrimSpace(q.Root) == "" {
		q.Root = "Root"
	}
	if len(q.Root) > 128 {
		return nil, errors.New("root name exceeds 128 bytes")
	}
	root := identifier(q.Root, false)
	used := names{"String": 1, "Vec": 1, "Option": 1, "Optional": 1, "Any": 1, "Array": 1, "Self": 1, "Serialize": 1, "Deserialize": 1, "True": 1, "False": 1, "None": 1}
	if used[root] != 0 {
		root += "Model"
	}
	if _, ok := v.(map[string]any); !ok {
		used[root] = 1
	}
	t, err := infer([]any{v}, root, used, 0)
	if err != nil {
		return nil, err
	}
	out := M{}
	for lang := range typeNames {
		if q.Language != "" && q.Language != "all" && q.Language != lang {
			continue
		}
		e := &emitter{lang: lang}
		if lang == "rust" {
			e.WriteString("use serde::{Serialize, Deserialize};\n\n")
		}
		if lang == "python" {
			e.WriteString("from dataclasses import dataclass\nfrom typing import Any, Optional\n\n")
		}
		s := e.render(t)
		if t.kind != "object" {
			alias := map[string]string{"go": "type %s %s", "typescript": "export type %s = %s;", "rust": "pub type %s = %s;", "python": "%s = %s"}
			fmt.Fprintf(e, alias[lang], root, s)
		}
		code := strings.TrimSpace(e.String()) + "\n"
		if lang == "go" {
			formatted, err := format.Source([]byte(code))
			if err != nil {
				return nil, err
			}
			code = string(formatted)
		}
		out[lang] = code
	}
	if len(out) == 0 {
		return nil, errors.New("unsupported language")
	}
	return out, nil
}
