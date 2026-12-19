package tools

import (
	"encoding/json"
	"reflect"
	"strings"
	"testing"
)

func TestSchemaRoundTrip(t *testing.T) {
	q := SchemaRequest{Mode: "infer", Input: `[{"a":1,"b":true,"c":null},{"a":2.2,"b":"test"}]`}
	d, e := JSONSchema(q)
	if e != nil {
		t.Fatal(e)
	}
	q.Schema, e = json.Marshal(d["schema"])
	if e != nil || !strings.Contains(string(q.Schema), `"required":["a","b"]`) || !strings.Contains(string(q.Schema), `"type":"number"`) {
		t.Fatal(string(q.Schema), e)
	}
	q.Mode = "validate"
	if d, e = JSONSchema(q); e != nil || d["valid"] != true {
		t.Fatal(d, e)
	}
	q.Input = `[{"a":false}]`
	if d, e = JSONSchema(q); e != nil || !reflect.DeepEqual(d["errors"], []string{"$[0].a: expected number, got boolean", "$[0].b: required"}) {
		t.Fatal(d, e)
	}
}
func TestSchemaConstraints(t *testing.T) {
	q := SchemaRequest{Mode: "validate", Input: `{"x":[0,4],"name":"é","extra":true,"a.b":1}`, Schema: json.RawMessage(`{"additionalProperties":false,"properties":{"x":{"minItems":3,"items":{"minimum":1,"maximum":3,"enum":[1,4]}},"name":{"maxLength":1,"minLength":2,"pattern":"^a"},"a.b":{"const":2}}}`)}
	d, e := JSONSchema(q)
	if e != nil || d["valid"] != false {
		t.Fatal(d, e)
	}
	errs := d["errors"].([]string)
	if len(errs) != 8 || !strings.Contains(strings.Join(errs, "\n"), "$['a.b']: does not match const") {
		t.Fatal(errs)
	}
	q.Schema = json.RawMessage(`{"properties":{"x":{"maxItems":1}}}`)
	if d, e = JSONSchema(q); e != nil || d["valid"] != false {
		t.Fatal(d, e)
	}
}

func TestSchemaBadRules(t *testing.T) {
	for _, rule := range []string{`{"type":"bad"}`, `{"required":false}`, `{"properties":{"missing":{"pattern":"["}}}`, `{"items":{"minLength":-1}}`, `{"minimum":"0"}`} {
		if _, e := JSONSchema(SchemaRequest{Mode: "validate", Input: "{}", Schema: json.RawMessage(rule)}); e == nil {
			t.Fatal(rule)
		}
	}
}
