package server

import (
	"crypto/subtle"
	"net"
	"net/http"
	"path"
	"strings"
)

func middleware(host, token string, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		w.Header().Set("X-Content-Type-Options", "nosniff")
		w.Header().Set("Referrer-Policy", "no-referrer")
		w.Header().Set("Content-Security-Policy", "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'self'")
		ip, _, _ := net.SplitHostPort(r.Host)
		origins := r.Header.Values("Origin")
		validOrigin := len(origins) == 0 || len(origins) == 1 && origins[0] == "http://"+host
		if r.Host != host || ip != "127.0.0.1" || !validOrigin || r.Header.Get("Sec-Fetch-Site") == "cross-site" {
			fail(w, 403, "invalid host or origin")
			return
		}
		if strings.HasPrefix(r.URL.Path, "/api/") && subtle.ConstantTimeCompare([]byte(r.Header.Get("X-Toolbench-Token")), []byte(token)) != 1 {
			fail(w, 403, "invalid token")
			return
		}
		// Reject aliases before ServeMux can redirect or unescape path segments.
		p := r.URL.Path
		if p != path.Clean(p) || r.URL.RawPath != "" || strings.ContainsAny(p, "\\%") {
			http.NotFound(w, r)
			return
		}
		next.ServeHTTP(w, r)
	})
}
