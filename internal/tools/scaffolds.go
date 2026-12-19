package tools

import (
	"errors"
	"fmt"
	"net"
	"net/netip"
	"regexp"
	"strconv"
	"strings"
)

var ignoreGroups = map[string]string{
	"go":        "bin/ coverage.out *.test *.exe *.prof",
	"rust":      "target/ **/*.rs.bk",
	"python":    "__pycache__/ *.py[cod] .venv/ .pytest_cache/ .mypy_cache/ *.egg-info/ build/ dist/",
	"node":      "node_modules/ npm-debug.log* yarn-error.log* .next/ coverage/ build/ dist/",
	"java":      "*.class *.jar target/ build/ .gradle/",
	"cpp":       "*.o *.obj *.so *.a *.dll *.exe build/ cmake-build-*/ CMakeFiles/ CMakeCache.txt",
	"docker":    "docker-compose.override.yml compose.override.yaml .docker/",
	"linux":     "*~ .Trash-*/ .directory",
	"macos":     ".DS_Store .AppleDouble .LSOverride ._*",
	"windows":   "Thumbs.db Desktop.ini $RECYCLE.BIN/",
	"vscode":    ".vscode/ *.code-workspace",
	"jetbrains": ".idea/ *.iml *.iws",
}

type GitignoreRequest struct{ Presets []string }

func Gitignore(q GitignoreRequest) (M, error) {
	seen := map[string]bool{}
	groups := []string{}
	for _, key := range q.Presets {
		rules, ok := ignoreGroups[key]
		if !ok {
			return nil, errors.New("unknown stack preset")
		}
		lines := []string{"# " + key}
		for _, rule := range strings.Fields(rules) {
			if !seen[rule] {
				lines = append(lines, rule)
				seen[rule] = true
			}
		}
		if len(lines) > 1 {
			groups = append(groups, strings.Join(lines, "\n"))
		}
	}
	if len(groups) == 0 {
		return nil, errors.New("select at least one preset")
	}
	return M{"output": strings.Join(groups, "\n\n") + "\n"}, nil
}

type NginxRequest struct {
	Domain, Mode, Upstream string
	TLS, Gzip, Websocket   bool
	SecurityHeaders        bool `json:"security_headers"`
}

var nginxLabel = regexp.MustCompile(`^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$`)

func nginxHost(s string) bool {
	if len(s) > 253 {
		return false
	}
	for _, part := range strings.Split(s, ".") {
		if !nginxLabel.MatchString(part) {
			return false
		}
	}
	return true
}

func Nginx(q NginxRequest) (M, error) {
	if !nginxHost(q.Domain) {
		return nil, errors.New("invalid domain")
	}
	if q.Mode != "proxy" && q.Mode != "spa" && q.Mode != "static" {
		return nil, errors.New("invalid server mode")
	}
	if q.Mode == "proxy" || q.Upstream != "" {
		host, port, e := net.SplitHostPort(q.Upstream)
		ip, _ := netip.ParseAddr(host)
		n, err := strconv.ParseUint(port, 10, 16)
		if e != nil || err != nil || n == 0 || ip.Zone() != "" || (!ip.IsValid() && !nginxHost(host)) || net.JoinHostPort(host, port) != q.Upstream {
			return nil, errors.New("expected upstream host:port")
		}
	}
	var b strings.Builder
	line := func(s string) { b.WriteString("    " + s + "\n") }
	if q.TLS {
		fmt.Fprintf(&b, "server {\n    listen 80;\n    server_name %s;\n    return 301 https://%s$request_uri;\n}\n\n", q.Domain, q.Domain)
	}
	b.WriteString("server {\n")
	if q.TLS {
		line("listen 443 ssl;")
		base := "/etc/letsencrypt/live/" + q.Domain + "/"
		line("ssl_certificate " + base + "fullchain.pem;")
		line("ssl_certificate_key " + base + "privkey.pem;")
		line("ssl_protocols TLSv1.2 TLSv1.3;")
	} else {
		line("listen 80;")
	}
	line("server_name " + q.Domain + ";")
	if q.SecurityHeaders {
		line("add_header X-Content-Type-Options nosniff always;")
		line("add_header X-Frame-Options SAMEORIGIN always;")
		line("add_header Referrer-Policy strict-origin-when-cross-origin always;")
		if q.TLS {
			line("add_header Strict-Transport-Security 'max-age=31536000' always;")
		}
	}
	if q.Gzip {
		line("gzip on;")
		line("gzip_vary on;")
		line("gzip_types text/css application/javascript application/json image/svg+xml;")
	}
	if q.Mode == "proxy" {
		line("location / {")
		line("    proxy_pass http://" + q.Upstream + ";")
		line("    proxy_http_version 1.1;")
		for _, h := range []string{"Host $host", "X-Real-IP $remote_addr", "X-Forwarded-For $proxy_add_x_forwarded_for", "X-Forwarded-Proto $scheme"} {
			line("    proxy_set_header " + h + ";")
		}
		if q.Websocket {
			line("    proxy_set_header Upgrade $http_upgrade;")
			line("    proxy_set_header Connection 'upgrade';")
		}
	} else {
		line("root /var/www/" + q.Domain + ";")
		line("index index.html;")
		line("location / {")
		fallback := "=404"
		if q.Mode == "spa" {
			fallback = "/index.html"
		}
		line("    try_files $uri $uri/ " + fallback + ";")
	}
	line("}")
	return M{"output": b.String() + "}\n"}, nil
}
