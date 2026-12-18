package tools

import (
	"fmt"
	"regexp"
	"strings"
	"testing"
	"time"
)

func TestCron(t *testing.T) {
	now := time.Date(2024, 1, 1, 0, 0, 0, 0, time.UTC)
	for expr, want := range map[string]string{"@daily": "2024-01-02T00:00", "@monthly": "2024-02-01T00:00", "@weekly": "2024-01-07T00:00", "@hourly": "2024-01-01T01:00", "*/15 9-17 * JAN MON-FRI": "2024-01-01T09:00", "0 0 29 2 *": "2024-02-29T00:00", "0,30 0 2 * 7": "2024-01-02T00:00"} {
		m, e := schedule(expr, now)
		if e != nil {
			t.Fatal(e)
		}
		runs := m["runs"].([]M)
		if len(runs) != 10 || !strings.HasPrefix(runs[0]["utc"].(string), want) {
			t.Error(expr, runs)
		}
	}
	for _, bad := range []string{"@yearly", "* * * *", "0 0 31 2 *", "60 * * * *", "* */0 * * *", "* * * * 7-1"} {
		if _, e := schedule(bad, now); e == nil {
			t.Error(bad)
		}
	}
}
func TestSubnet(t *testing.T) {
	for _, tc := range []struct{ prefix, first, last, total, scope string }{
		{"192.168.1.99/24", "192.168.1.1", "192.168.1.254", "256", "private"}, {"100.64.1.1/31", "100.64.1.0", "100.64.1.1", "2", "CGNAT"}, {"127.0.0.1/32", "127.0.0.1", "127.0.0.1", "1", "loopback"}, {"::/0", "::", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff", "340282366920938463463374607431768211456", "special"},
	} {
		m, e := CIDR(Request{Input: tc.prefix, Other: tc.last})
		if e != nil || m["contains"] != true || fmt.Sprint(m["first"]) != tc.first || fmt.Sprint(m["last"]) != tc.last || m["total"] != tc.total || m["scope"] != tc.scope {
			t.Error(m, e)
		}
	}
}
func TestContrast(t *testing.T) {
	for s, want := range map[string]string{"#abc": "#AABBCC", "#00000080": "#7F7F7F", "rgb(0, 255, 0)": "#00FF00", "hsl(240,100%,50%)": "#0000FF"} {
		m, e := Color(Request{Input: s})
		if e != nil || m["hex"] != want || len(m["palette"].([]string)) != 9 {
			t.Error(m, e)
		}
	}
	m, _ := Color(Request{Input: "#000"})
	if m["ratio"] != 21. || m["AAA normal"] != true {
		t.Error(m)
	}
	for _, bad := range []string{"#0000", "rgb(300,1,1)", "hsl(0,1,2)", "#xyz"} {
		if _, e := Color(Request{Input: bad}); e == nil {
			t.Error(bad)
		}
	}
}
func TestGenerators(t *testing.T) {
	for mode, pattern := range map[string]string{"password": ".{21}", "passphrase": "([a-z]+-){9}[a-z]+", "ulid": "[0-7][0-9A-HJKMNP-TV-Z]{25}", "uuidv4": "[a-f0-9-]{14}4...-[89ab][a-f0-9-]{16}", "uuidv7": "[a-f0-9-]{14}7...-[89ab][a-f0-9-]{16}", "nanoid": "[a-zA-Z0-9_-]{21}"} {
		m, e := Secrets(Request{Mode: mode, Count: 100})
		if e != nil || m["entropy_bits"].(float64) < 60 {
			t.Fatal(m, e)
		}
		re := regexp.MustCompile("^" + pattern + "$")
		prev := ""
		for _, s := range m["values"].([]string) {
			if !re.MatchString(s) || mode == "uuidv7" && prev >= s {
				t.Fatal(mode, s)
			}
			prev = s
		}
	}
}
