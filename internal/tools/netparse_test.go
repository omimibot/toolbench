package tools

import (
	"strings"
	"testing"
)

func TestIPConvert(t *testing.T) {
	d, e := IPConvert(ParseInput{"3232235777"})
	if e != nil || d["canonical"] != "192.168.1.1" || d["hex"] != "0xc0a80101" || d["mapped_ipv6"] != "::ffff:192.168.1.1" || d["ptr"] != "1.1.168.192.in-addr.arpa" {
		t.Fatal(d, e)
	}
	for s, want := range map[string]string{"fd00::1": "private", "::1": "loopback", "fe80::2": "link-local", "100.127.255.255": "CGNAT", "ff02::1": "multicast", "8.8.8.8": "public"} {
		d, e = IPConvert(ParseInput{s})
		if e != nil || d["scope"] != want {
			t.Fatal(d, e)
		}
		if strings.Contains(s, ":") && (len(d["expanded"].(string)) != 39 || !strings.HasSuffix(d["ptr"].(string), "ip6.arpa")) {
			t.Fatal(d)
		}
	}
	for _, s := range []string{"-1", "4294967296", "invalid", "::1%eth0"} {
		if _, e = IPConvert(ParseInput{s}); e == nil {
			t.Fatal(s)
		}
	}
}
func TestUserAgent(t *testing.T) {
	for _, c := range [][4]string{
		{"Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0 Edg/121.1", "Edge", "121.1", "desktop"},
		{"Mozilla/5.0 (iPhone; CPU iPhone OS 17_1) Version/17.0 Mobile Safari/601", "Safari", "17.0", "mobile"},
		{"Mozilla/5.0 (Linux; Android 13) Chrome/125.0", "Chrome", "125.0", "tablet"},
		{"Googlebot/2.1", "Googlebot", "2.1", "bot"}, {"curl/8.3", "curl", "8.3", "cli"},
	} {
		d, e := UserAgent(ParseInput{c[0]})
		if e != nil || d["browser"] != c[1] || d["browser_version"] != c[2] || d["device_type"] != c[3] {
			t.Fatal(d, e)
		}
	}
}
