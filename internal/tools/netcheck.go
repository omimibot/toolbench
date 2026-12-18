package tools

import (
	"context"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"net"
	"net/netip"
	"strconv"
	"strings"
	"time"

	"github.com/omimibot/toolbench/internal/safehttp"
)

type resolver interface {
	LookupNetIP(context.Context, string, string) ([]netip.Addr, error)
	LookupCNAME(context.Context, string) (string, error)
	LookupMX(context.Context, string) ([]*net.MX, error)
	LookupTXT(context.Context, string) ([]string, error)
	LookupNS(context.Context, string) ([]*net.NS, error)
}

func hostname(r Request) (string, error) {
	h := r.Host
	if h == "" {
		h = r.Input
		if h == "" {
			h = r.Target
		}
	}
	h = strings.TrimSuffix(strings.TrimSpace(h), ".")
	u, e := safehttp.Parse("https://" + h)
	if e != nil || strings.HasSuffix(h, ".") || u.Hostname() != h || !strings.Contains(h, ".") || net.ParseIP(h) != nil {
		return "", errors.New("expected a fully qualified hostname")
	}
	return h, nil
}

func DNS(ctx context.Context, r Request) (M, error) { return lookupDNS(ctx, r, net.DefaultResolver) }

func lookupDNS(ctx context.Context, r Request, res resolver) (M, error) {
	h, e := hostname(r)
	if e != nil {
		return nil, e
	}
	ctx, cancel := context.WithTimeout(ctx, 6*time.Second)
	defer cancel()
	h += "."
	result := M{}
	failures := M{}
	record := func(k string) func(any, error) {
		return func(v any, e error) {
			result[k] = v
			if e != nil {
				failures[k] = e.Error()
			}
		}
	}
	record("A")(res.LookupNetIP(ctx, "ip4", h))
	record("AAAA")(res.LookupNetIP(ctx, "ip6", h))
	record("CNAME")(res.LookupCNAME(ctx, h))
	record("MX")(res.LookupMX(ctx, h))
	record("TXT")(res.LookupTXT(ctx, h))
	record("NS")(res.LookupNS(ctx, h))
	if len(failures) > 0 {
		result["errors"] = failures
	}
	return result, nil
}

func TLSInspect(ctx context.Context, r Request) (M, error) {
	return inspectTLS(ctx, r, net.DefaultResolver, (&net.Dialer{}).DialContext)
}

func inspectTLS(ctx context.Context, r Request, res resolver, dial func(context.Context, string, string) (net.Conn, error)) (M, error) {
	h, e := hostname(r)
	if e != nil {
		return nil, e
	}
	if r.Port == 0 {
		r.Port = 443
	}
	if r.Port != 443 && r.Port != 8443 {
		return nil, errors.New("expected port 443 or 8443")
	}
	ctx, cancel := context.WithTimeout(ctx, 8*time.Second)
	defer cancel()
	ips, e := res.LookupNetIP(ctx, "ip", h+".")
	if e != nil || len(ips) == 0 {
		return nil, errors.New("hostname lookup failed")
	}
	for _, ip := range ips {
		if !safehttp.Public(ip) {
			return nil, errors.New("non-public address")
		}
	}
	raw, e := dial(ctx, "tcp", net.JoinHostPort(ips[0].Unmap().String(), strconv.Itoa(r.Port)))
	if e != nil {
		return nil, e
	}
	defer raw.Close()
	// Inspect even invalid chains. Verify separately and never send application data.
	conn := tls.Client(raw, &tls.Config{ServerName: h, InsecureSkipVerify: true, NextProtos: []string{"h2", "http/1.1"}})
	if e = conn.HandshakeContext(ctx); e != nil {
		return nil, e
	}
	state := conn.ConnectionState()
	pool := x509.NewCertPool()
	var chain []M
	for i, c := range state.PeerCertificates {
		if i > 0 {
			pool.AddCert(c)
		}
		sans := append([]string{}, c.DNSNames...)
		for _, ip := range c.IPAddresses {
			sans = append(sans, ip.String())
		}
		sans = append(sans, c.EmailAddresses...)
		for _, uri := range c.URIs {
			sans = append(sans, uri.String())
		}
		chain = append(chain, M{"subject": c.Subject.String(), "issuer": c.Issuer.String(), "sans": sans, "expiry": c.NotAfter, "days_remaining": int(time.Until(c.NotAfter).Hours() / 24), "sha256": fmt.Sprintf("%X", sha256.Sum256(c.Raw))})
	}
	_, e = state.PeerCertificates[0].Verify(x509.VerifyOptions{DNSName: h, Intermediates: pool})
	out := M{"version": tls.VersionName(state.Version), "cipher_suite": tls.CipherSuiteName(state.CipherSuite), "alpn": state.NegotiatedProtocol, "verified": e == nil, "chain": chain}
	if e != nil {
		out["verification_error"] = e.Error()
	}
	return out, nil
}
