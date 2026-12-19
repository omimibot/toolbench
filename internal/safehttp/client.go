// Package safehttp fetches public HTTP resources with per-hop DNS pinning.
package safehttp

import (
	"context"
	"errors"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode"
)

var invalid = errors.New("expected a public HTTP(S) URL on port 80 or 443")
var numeric = regexp.MustCompile(`(?i)^(0x[0-9a-f]+|[0-9]+)$`)
var label = regexp.MustCompile(`(?i)^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`)
var globalIPv6 = netip.MustParsePrefix("2000::/3")
var special []netip.Prefix

func init() {
	for _, s := range strings.Fields("0.0.0.0/8 100.64.0.0/10 192.0.0.0/24 192.0.2.0/24 192.88.99.0/24 198.18.0.0/15 198.51.100.0/24 203.0.113.0/24 240.0.0.0/4 2001::/23 2001:db8::/32 2002::/16 3fff::/20") {
		special = append(special, netip.MustParsePrefix(s))
	}
}

// Public reports whether an address is eligible for direct public network connections.
func Public(a netip.Addr) bool {
	if a.Zone() != "" {
		return false
	}
	a = a.Unmap()
	if !a.IsGlobalUnicast() || a.IsPrivate() || a.Is6() && !globalIPv6.Contains(a) {
		return false
	}
	for _, p := range special {
		if p.Contains(a) {
			return false
		}
	}
	return true
}

// Parse validates syntax and literal addresses without network access.
func Parse(raw string) (*url.URL, error) {
	if len(raw) > 16384 {
		return nil, invalid
	}
	u, e := url.Parse(raw)
	if e != nil || strings.Contains(raw, " ") || strings.IndexFunc(raw, unicode.IsControl) >= 0 || strings.Contains(raw, "\\") || u.Opaque != "" || u.User != nil || u.Scheme != "https" && u.Scheme != "http" || strings.HasSuffix(u.Host, ":") || u.Port() != "" && u.Port() != "80" && u.Port() != "443" {
		return nil, invalid
	}
	h := u.Hostname()
	if a, e := netip.ParseAddr(h); e == nil {
		if !Public(a) || a.Is6() != strings.HasPrefix(u.Host, "[") {
			return nil, invalid
		}
	} else {
		if strings.Contains(u.Host, "[") || len(h) > 253 {
			return nil, invalid
		}
		parts := strings.Split(strings.TrimSuffix(h, "."), ".")
		if strings.EqualFold(parts[len(parts)-1], "localhost") {
			return nil, invalid
		}
		if numeric.MatchString(parts[len(parts)-1]) {
			return nil, invalid
		}
		for _, v := range parts {
			if !label.MatchString(v) {
				return nil, invalid
			}
		}
	}
	return u, nil
}

type Client struct {
	lookup func(context.Context, string, string) ([]netip.Addr, error)
	dial   func(context.Context, string, string) (net.Conn, error)
}

func New() *Client {
	return &Client{net.DefaultResolver.LookupNetIP, (&net.Dialer{Timeout: 3 * time.Second}).DialContext}
}

func (c *Client) resolve(ctx context.Context, raw string) (*url.URL, string, error) {
	u, e := Parse(raw)
	if e != nil {
		return nil, "", e
	}
	ips, e := c.lookup(ctx, "ip", u.Hostname())
	if e != nil || len(ips) == 0 {
		return nil, "", invalid
	}
	for _, ip := range ips {
		if !Public(ip) {
			return nil, "", invalid
		}
	}
	return u, ips[0].Unmap().String(), nil
}

func (c *Client) Validate(ctx context.Context, raw string) error {
	ctx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	_, _, e := c.resolve(ctx, raw)
	return e
}

type Response struct {
	FinalURL    string   `json:"final_url"`
	Redirects   []string `json:"redirects"`
	Status      int      `json:"status"`
	ContentType string   `json:"content_type"`
}

// Fetch invokes open only for the final response. The caller owns the writer.
func (c *Client) Fetch(ctx context.Context, raw string, limit int64, open func(Response) (io.Writer, error)) (Response, error) {
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	out := Response{Redirects: []string{}}
	if open == nil {
		return out, invalid
	}
	if limit <= 0 || limit > 1<<30 {
		return out, errors.New("invalid byte limit")
	}
	for {
		u, ip, e := c.resolve(ctx, raw)
		if e != nil {
			return out, e
		}
		req, e := http.NewRequestWithContext(ctx, "GET", raw, nil)
		if e != nil {
			return out, e
		}
		tr := c.transport(ip)
		res, e := tr.RoundTrip(req)
		if e != nil {
			return out, e
		}
		switch res.StatusCode {
		case 301, 302, 303, 307, 308:
			res.Body.Close()
			if len(out.Redirects) >= 5 {
				return out, errors.New("too many redirects")
			}
			if len(res.Header.Values("Location")) != 1 {
				return out, invalid
			}
			loc := res.Header.Get("Location")
			next, e := u.Parse(loc)
			if e != nil || loc == "" {
				return out, invalid
			}
			out.Redirects = append(out.Redirects, raw)
			raw = next.String()
			continue
		}
		defer res.Body.Close()
		out.FinalURL = raw
		out.Status = res.StatusCode
		out.ContentType = res.Header.Get("Content-Type")
		w, e := open(out)
		if e != nil {
			return out, e
		}
		if w == nil {
			return out, invalid
		}
		n, e := io.Copy(w, io.LimitReader(res.Body, limit))
		if e == nil && n == limit {
			if extra, err := io.CopyN(io.Discard, res.Body, 1); extra != 0 {
				e = errors.New("response exceeds byte limit")
			} else if err != io.EOF {
				e = err
			}
		}
		return out, e
	}
}

// RoundTrip sends exactly one request. Explicit localhost access never uses DNS.
func (c *Client) RoundTrip(req *http.Request, allowLoopback bool) (*http.Response, error) {
	if req == nil || req.URL == nil {
		return nil, invalid
	}
	u := req.URL
	if u.Opaque != "" || req.Host != "" && !strings.EqualFold(req.Host, u.Host) {
		return nil, invalid
	}
	if p := u.Port(); p != "" {
		if n, e := strconv.ParseUint(p, 10, 16); e != nil || n == 0 {
			return nil, invalid
		}
	}
	if u.User != nil || (u.Scheme != "http" && u.Scheme != "https") || strings.HasSuffix(u.Host, ":") {
		return nil, invalid
	}
	ip := ""
	if allowLoopback {
		h := strings.ToLower(u.Hostname())
		switch h {
		case "localhost", "127.0.0.1":
			if strings.HasPrefix(u.Host, "[") {
				return nil, invalid
			}
			ip = "127.0.0.1"
		case "::1":
			if !strings.HasPrefix(u.Host, "[::1]") {
				return nil, invalid
			}
			ip = "::1"
		}
	}
	if ip == "" {
		_, pinned, err := c.resolve(req.Context(), u.String())
		if err != nil {
			return nil, err
		}
		ip = pinned
	}
	return c.transport(ip).RoundTrip(req)
}

func (c *Client) transport(ip string) *http.Transport {
	return &http.Transport{Proxy: nil, DisableKeepAlives: true, MaxResponseHeaderBytes: 32 << 10, DialContext: func(ctx context.Context, network, addr string) (net.Conn, error) {
		_, port, e := net.SplitHostPort(addr)
		if e != nil {
			return nil, e
		}
		return c.dial(ctx, network, net.JoinHostPort(ip, port))
	}}
}
