package safehttp

import (
	"context"
	"crypto/tls"
	"io"
	"log"
	"net"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"strings"
	"testing"
	"time"
)

func TestRejected(t *testing.T) {
	for _, host := range strings.Fields("localhost LOCALHOST. api.localhost 0.0.0.0 0.3.2.1 127.0.0.1 10.0.0.1 172.17.0.1 192.168.0.1 100.64.0.1 169.254.169.254 192.0.2.1 198.18.1.1 198.51.100.1 203.0.113.1 224.0.0.1 240.1.1.1 [::] [::1] [fe80::1] [ff02::1] [fc00::1] [::ffff:127.0.0.1] [::ffff:8.8.8.8%25eth0] [::ffff:100.127.0.1] [2001:db8::1] [2001:4860::1%25eth0] 0177.0.0.1 127.1 0x7f000001 2130706433 8.8.8.8. user@example.org example.org:8080 example.org:") {
		if _, e := Parse("http://" + host); e == nil {
			t.Error(host)
		}
	}
	for _, s := range []string{"http:opaque", "//example.org", "file:///etc", "https://foo/\n", "https://foo/\x7f"} {
		if _, e := Parse(s); e == nil {
			t.Error(s)
		}
	}
	for _, s := range []string{"https://[2606:4700:4700::1111]", "http://[::ffff:8.8.8.8]:80/", "https://example.org:443"} {
		if _, e := Parse(s); e != nil {
			t.Error(s)
		}
	}
}

func TestValidateMixed(t *testing.T) {
	c := New()
	c.lookup = func(context.Context, string, string) ([]netip.Addr, error) {
		return []netip.Addr{netip.MustParseAddr("8.8.8.8"), netip.MustParseAddr("::ffff:10.1.2.3")}, nil
	}
	if c.Validate(context.Background(), "http://example.org") == nil {
		t.Fatal("mixed answers accepted")
	}
}

func TestFetch(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Host != "example.org" {
			t.Error(r.Host)
		}
		switch r.URL.Path {
		case "/private":
			http.Redirect(w, r, "http://127.0.0.1", 302)
		case "/loop":
			http.Redirect(w, r, "/loop", 302)
		case "/next":
			http.Redirect(w, r, "/ok", 301)
		case "/headers":
			w.Header().Set("X-Large", strings.Repeat("x", 34<<10))
		case "/slow":
			<-r.Context().Done()
		default:
			io.WriteString(w, "12345")
		}
	}))
	defer srv.Close()
	c := New()
	c.lookup = func(ctx context.Context, _, host string) ([]netip.Addr, error) {
		if _, ok := ctx.Deadline(); !ok || host != "example.org" {
			t.Error(host)
		}
		return []netip.Addr{netip.MustParseAddr("::ffff:8.8.8.8")}, nil
	}
	c.dial = func(ctx context.Context, network, address string) (net.Conn, error) {
		if address != "8.8.8.8:80" {
			t.Error(address)
		}
		return (&net.Dialer{}).DialContext(ctx, network, srv.Listener.Addr().String())
	}
	for _, path := range []string{"private", "loop", "headers", "slow", "big", "next"} {
		ctx, cancel := context.WithTimeout(context.Background(), time.Second)
		if path == "slow" {
			cancel()
			ctx, cancel = context.WithTimeout(context.Background(), 50*time.Millisecond)
		}
		size := int64(5)
		if path == "big" {
			size--
		}
		var b strings.Builder
		res, e := c.Fetch(ctx, "http://example.org/"+path, size, func(Response) (io.Writer, error) { return &b, nil })
		cancel()
		if path == "next" {
			if e != nil || len(res.Redirects) != 1 || res.FinalURL != "http://example.org/ok" || b.String() != "12345" {
				t.Fatal(res, e)
			}
		} else if e == nil || int64(b.Len()) > size {
			t.Error(path)
		}
	}
}

func TestTLSName(t *testing.T) {
	c := New()
	names := make(chan string, 1)
	srv := httptest.NewUnstartedServer(http.NotFoundHandler())
	srv.Config.ErrorLog = log.New(io.Discard, "", 0)
	srv.TLS = &tls.Config{GetConfigForClient: func(h *tls.ClientHelloInfo) (*tls.Config, error) {
		names <- h.ServerName
		return nil, nil
	}}
	srv.StartTLS()
	defer srv.Close()
	c.lookup = func(context.Context, string, string) ([]netip.Addr, error) {
		return []netip.Addr{netip.MustParseAddr("8.8.8.8")}, nil
	}
	c.dial = func(ctx context.Context, n, a string) (net.Conn, error) {
		if a != "8.8.8.8:443" {
			t.Error(a)
		}
		return (&net.Dialer{}).DialContext(ctx, n, srv.Listener.Addr().String())
	}
	_, e := c.Fetch(context.Background(), "https://example.org", 1<<20, func(Response) (io.Writer, error) { return io.Discard, nil })
	if e == nil {
		t.Fatal("untrusted certificate accepted")
	}
	select {
	case s := <-names:
		if s != "example.org" {
			t.Error(s)
		}
	default:
		t.Fatal("missing TLS client hello")
	}
}

func TestPinnedRoundTrip(t *testing.T) {
	c := New()
	c.lookup = func(context.Context, string, string) ([]netip.Addr, error) { return nil, nil }
	if c.Validate(context.Background(), "https://example.org") == nil {
		t.Fatal("empty DNS response")
	}
	for _, a := range []string{"2002::1", "2001::1", "3fff::1", "::ffff:127.0.0.2", "fe80::1%eth0"} {
		if Public(netip.MustParseAddr(a)) {
			t.Error(a)
		}
	}
	for _, raw := range []string{"http://[localhost]", "http://[127.0.0.1]", "http://localhost:0", "http://[::1]:65536", "http://user@localhost", "http://127.0.0.2"} {
		req, err := http.NewRequest("GET", raw, nil)
		if err == nil {
			if _, err := c.RoundTrip(req, true); err == nil {
				t.Error(raw)
			}
		}
	}
	if _, err := c.RoundTrip(nil, true); err == nil {
		t.Error("nil request")
	}
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(204) }))
	defer srv.Close()
	for host, want := range map[string]string{"LOCALHOST:8123": "127.0.0.1:8123", "[::1]:9000": "[::1]:9000", "127.0.0.1": "127.0.0.1:80", "example.org": "[2606:4700::1111]:80"} {
		c.lookup = func(_ context.Context, _, h string) ([]netip.Addr, error) {
			if h != "example.org" {
				t.Error("unexpected lookup", h)
			}
			return []netip.Addr{netip.MustParseAddr("2606:4700::1111")}, nil
		}
		c.dial = func(ctx context.Context, network, addr string) (net.Conn, error) {
			if addr != want {
				t.Error(addr, want)
			}
			return (&net.Dialer{}).DialContext(ctx, network, srv.Listener.Addr().String())
		}
		req, _ := http.NewRequest("GET", "http://"+host, nil)
		res, err := c.RoundTrip(req, true)
		if err != nil {
			t.Fatal(err)
		}
		res.Body.Close()
		req.Host = "different.test"
		if _, err = c.RoundTrip(req, true); err == nil {
			t.Error("host override")
		}
	}
}
func TestFetchAmbiguousRedirect(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Add("Location", "/one")
		w.Header().Add("Location", "/two")
		w.WriteHeader(302)
	}))
	defer srv.Close()
	c := New()
	c.dial = func(ctx context.Context, network, addr string) (net.Conn, error) {
		return (&net.Dialer{}).DialContext(ctx, network, srv.Listener.Addr().String())
	}
	if _, err := c.Fetch(context.Background(), "http://8.8.8.8", 10, func(Response) (io.Writer, error) { return io.Discard, nil }); err != invalid {
		t.Fatal(err)
	}
}
