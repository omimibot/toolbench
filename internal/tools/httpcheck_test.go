package tools

import "testing"

func TestHTTPHeaders(t *testing.T) {
	const h = `Content-Security-Policy: default-src 'self'
strict-transport-security: max-age=31536000; includeSubDomains
X-Frame-Options: DENY
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
Permissions-Policy: camera=()
Cross-Origin-Opener-Policy: same-origin
Set-Cookie: id=x; HttpOnly; Secure; SameSite=Lax`
	m, e := HTTPHeaders(Request{Input: "HTTP/2 200\r\n" + h})
	if e != nil || m["score"] != 100 || m["grade"] != "A" {
		t.Fatal(m, e)
	}
	m, e = HTTPHeaders(Request{Input: h + "\nSet-Cookie: bad=1"})
	if e != nil || m["score"] != 90 {
		t.Fatal(m, e)
	}
	m, e = HTTPHeaders(Request{Mode: "status", Input: "404"})
	if e != nil || m["description"] != "Not Found" {
		t.Fatal(m, e)
	}
	m, e = HTTPHeaders(Request{Mode: "mime", Input: ".json"})
	if e != nil || m["mime"] != "application/json" {
		t.Fatal(m, e)
	}
}
