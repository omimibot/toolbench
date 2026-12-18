package tools

import (
	"bufio"
	"errors"
	"mime"
	"net/http"
	"net/textproto"
	"sort"
	"strconv"
	"strings"
)

var mediaTypes = map[string]string{
	"json":  "application/json",
	"xml":   "application/xml",
	"html":  "text/html",
	"htm":   "text/html",
	"css":   "text/css",
	"js":    "text/javascript",
	"mjs":   "text/javascript",
	"txt":   "text/plain",
	"csv":   "text/csv",
	"md":    "text/markdown",
	"pdf":   "application/pdf",
	"zip":   "application/zip",
	"gz":    "application/gzip",
	"wasm":  "application/wasm",
	"png":   "image/png",
	"jpeg":  "image/jpeg",
	"jpg":   "image/jpeg",
	"gif":   "image/gif",
	"svg":   "image/svg+xml",
	"webp":  "image/webp",
	"avif":  "image/avif",
	"ico":   "image/x-icon",
	"mp3":   "audio/mpeg",
	"wav":   "audio/wav",
	"m4a":   "audio/mp4",
	"mp4":   "video/mp4",
	"webm":  "video/webm",
	"ogg":   "audio/ogg",
	"woff2": "font/woff2",
	"bin":   "application/octet-stream",
}

func HTTPHeaders(q Request) (M, error) {
	s := strings.TrimSpace(q.Input)
	switch q.Mode {
	case "status":
		n, e := strconv.Atoi(s)
		if e != nil || http.StatusText(n) == "" {
			return nil, errors.New("unknown status code")
		}
		return M{"status": n, "description": http.StatusText(n)}, nil
	case "mime":
		s = strings.TrimPrefix(strings.ToLower(s), ".")
		if t := mediaTypes[s]; t != "" {
			s = t
		} else if t, _, e := mime.ParseMediaType(s); e == nil {
			s = t
		}
		var exts []string
		for k, v := range mediaTypes {
			if v == s {
				exts = append(exts, "."+k)
			}
		}
		if len(exts) == 0 {
			return nil, errors.New("unknown extension or MIME type")
		}
		sort.Strings(exts)
		return M{"mime": s, "extensions": exts}, nil
	case "", "headers":
	default:
		return nil, errors.New("unknown reference mode")
	}
	if strings.HasPrefix(s, "HTTP/") {
		_, s, _ = strings.Cut(s, "\n")
	}
	h, e := textproto.NewReader(bufio.NewReader(strings.NewReader(s + "\n\n"))).ReadMIMEHeader()
	if e != nil {
		return nil, errors.New("invalid HTTP headers")
	}
	score := 0
	findings := []M{}
	add := func(name string, weight int, pass bool, advice string) {
		status := "weak"
		if pass {
			score += weight
			status = "pass"
			advice = ""
		} else if h.Get(name) == "" {
			status = "missing"
		}
		findings = append(findings, M{"header": name, "status": status, "advice": advice})
	}
	get := func(k string) string { return strings.ToLower(strings.TrimSpace(h.Get(k))) }
	csp := get("Content-Security-Policy")
	restricted := false
	for _, d := range strings.Split(csp, ";") {
		f := strings.Fields(d)
		if len(f) > 1 && (f[0] == "default-src" || f[0] == "script-src") {
			restricted = true
		}
	}
	add("Content-Security-Policy", 25, restricted && !strings.Contains(csp, "*") && !strings.Contains(csp, "'unsafe-"), "Restrict default-src or script-src to trusted sources. Avoid wildcards, unsafe-inline and unsafe-eval.")
	age := 0
	for _, d := range strings.Split(get("Strict-Transport-Security"), ";") {
		k, v, _ := strings.Cut(d, "=")
		if strings.TrimSpace(k) == "max-age" {
			age, _ = strconv.Atoi(strings.TrimSpace(v))
		}
	}
	add("Strict-Transport-Security", 15, age >= 31536000, "Serve over HTTPS and set max-age to at least 31536000 once ready.")
	frame := get("X-Frame-Options")
	add("X-Frame-Options", 10, frame == "deny" || frame == "sameorigin", "Use DENY or SAMEORIGIN and configure CSP frame-ancestors.")
	add("X-Content-Type-Options", 10, get("X-Content-Type-Options") == "nosniff", "Set nosniff and serve correct MIME types.")
	ref := get("Referrer-Policy")
	add("Referrer-Policy", 10, ref == "no-referrer" || ref == "same-origin" || ref == "strict-origin" || ref == "strict-origin-when-cross-origin", "Use strict-origin-when-cross-origin or no-referrer.")
	pp := get("Permissions-Policy")
	add("Permissions-Policy", 10, strings.Contains(pp, "=(") && strings.HasSuffix(pp, ")") && !strings.Contains(pp, "*"), "Restrict unused features, for example camera=(), microphone=().")
	add("Cross-Origin-Opener-Policy", 10, get("Cross-Origin-Opener-Policy") == "same-origin", "Use same-origin where compatible with popup flows.")
	cookies := (&http.Response{Header: http.Header(h)}).Cookies()
	secure := len(cookies) == len(h.Values("Set-Cookie"))
	for _, c := range cookies {
		secure = secure && c.HttpOnly && c.Secure && c.SameSite > http.SameSiteDefaultMode
	}
	add("Set-Cookie", 10, secure, "Set HttpOnly, Secure and an explicit SameSite on each session cookie.")
	if len(h.Values("Set-Cookie")) == 0 {
		findings[len(findings)-1]["status"] = "not applicable"
	}
	grade := "F"
	for i, g := range []string{"A", "B", "C", "D", "E"} {
		if score >= 90-10*i {
			grade = g
			break
		}
	}
	return M{"score": score, "grade": grade, "findings": findings}, nil
}
