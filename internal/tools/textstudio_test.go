package tools

import (
	"strings"
	"testing"
)

func TestSafeMarkdown(t *testing.T) {
	r, e := Markdown(Source{"# A\n\n<script>alert(1)</script> [x](javascript:alert) [ok](https://example.org) **b** *i* `code`\n- item\n1. entry\n> quote\n---\n|a|b|\n|---|---|\n|1|2|\n```\n<img src=x>\n```"})
	s := r["html"].(string)
	if e != nil || strings.Contains(s, "<script") || strings.Contains(s, "javascript:") || strings.Contains(s, "<img") {
		t.Fatal(s, e)
	}
	for _, v := range []string{"<h1>", "<strong>", "<em>", "<code>", "<ul>", "<ol>", "<blockquote>", "<hr>", "<table>", "<pre>", "href=\"https://example.org\""} {
		if !strings.Contains(s, v) {
			t.Fatal(s, v)
		}
	}
}

func TestStudioTransforms(t *testing.T) {
	for mode, want := range map[string]string{"camel": "httpServer", "pascal": "HttpServer", "snake": "http_server", "screaming": "HTTP_SERVER", "kebab": "http-server", "title": "Http Server", "upper": "HTTPSERVER", "lower": "httpserver"} {
		r, e := TextStudio(TextInput{Mode: mode, Input: "HTTPServer"})
		if e != nil || r["output"] != want {
			t.Fatal(r, e)
		}
	}
	for mode, want := range map[string]string{"sort": "a\na\nb", "reverse": "a\na\nb", "unique": "b\na", "trim": "b\na\na"} {
		r, e := TextStudio(TextInput{Mode: mode, Input: "b\na\na"})
		if e != nil || r["output"] != want {
			t.Fatal(r, e)
		}
	}
	r, _ := TextStudio(TextInput{Input: "é\na"})
	if r["characters"] != 3 || r["bytes"] != 4 || r["lines"] != 2 || r["words"] != 2 {
		t.Fatal(r)
	}
	r, e := TextStudio(TextInput{Mode: "base", Input: "ff", Base: 16})
	if e != nil || r["binary"] != "11111111" || r["decimal"] != "255" || r["octal"] != "377" {
		t.Fatal(r, e)
	}
}
