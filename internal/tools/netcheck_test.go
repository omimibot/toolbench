package tools

import (
	"context"
	"crypto/tls"
	"net"
	"net/http/httptest"
	"net/netip"
	"testing"
)

type fakeResolver struct{ ips []netip.Addr }

func (f fakeResolver) LookupNetIP(ctx context.Context, network, h string) ([]netip.Addr, error) {
	if _, ok := ctx.Deadline(); !ok {
		panic("no deadline")
	}
	return f.ips, nil
}
func (fakeResolver) LookupCNAME(context.Context, string) (string, error) {
	return "alias.example.", nil
}
func (fakeResolver) LookupTXT(context.Context, string) ([]string, error) {
	return []string{"text"}, nil
}
func (fakeResolver) LookupMX(context.Context, string) ([]*net.MX, error) {
	return []*net.MX{{Host: "mail.example."}}, nil
}
func (fakeResolver) LookupNS(context.Context, string) ([]*net.NS, error) {
	return []*net.NS{{Host: "ns.example."}}, nil
}
func TestInspectNetwork(t *testing.T) {
	ctx := context.Background()
	f := fakeResolver{[]netip.Addr{netip.MustParseAddr("8.8.8.8")}}
	q := Request{Host: "site.example"}
	m, e := lookupDNS(ctx, q, f)
	if e != nil || len(m) != 6 || m["CNAME"] != "alias.example." {
		t.Fatal(m, e)
	}
	s := httptest.NewTLSServer(nil)
	defer s.Close()
	dial := func(ctx context.Context, network, addr string) (net.Conn, error) {
		if addr != "8.8.8.8:443" {
			t.Fatal(addr)
		}
		client, server := net.Pipe()
		go func() {
			defer server.Close()
			c := tls.Server(server, &tls.Config{Certificates: s.TLS.Certificates, NextProtos: []string{"h2"}})
			c.HandshakeContext(ctx)
		}()
		return client, nil
	}
	m, e = inspectTLS(ctx, q, f, dial)
	if e != nil || m["verified"] != false || m["alpn"] != "h2" || len(m["chain"].([]M)[0]["sha256"].(string)) != 64 {
		t.Fatal(m, e)
	}
	for _, ip := range []string{"127.0.0.1", "10.1.1.1", "169.254.169.254", "100.64.0.1", "::ffff:127.0.0.1", "fe80::1", "fc00::1"} {
		if _, e = inspectTLS(ctx, q, fakeResolver{append(f.ips, netip.MustParseAddr(ip))}, nil); e == nil {
			t.Fatal(ip)
		}
	}
	for _, q := range []Request{{Host: "site.example", Port: 80}, {Host: "localhost"}, {Host: "site.example/evil"}, {Host: "127.0.0.1"}} {
		if _, e = inspectTLS(ctx, q, f, nil); e == nil {
			t.Fatal(q)
		}
	}
}
