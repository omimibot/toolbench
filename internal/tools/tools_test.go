package tools

import (
	"archive/tar"
	"archive/zip"
	"bytes"
	"compress/gzip"
	"context"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func ok(t *testing.T, e error) {
	t.Helper()
	if e != nil {
		t.Fatal(e)
	}
}

func run(t *testing.T, h Handler, q Request) M { t.Helper(); v, e := h(q); ok(t, e); return v }
func enc(s string) string                      { return base64.StdEncoding.EncodeToString([]byte(s)) }
func contains(t *testing.T, v any, parts ...string) {
	t.Helper()
	b, e := json.Marshal(v)
	ok(t, e)
	for _, s := range parts {
		if !bytes.Contains(b, []byte(s)) {
			t.Fatalf("missing %q in %.500s", s, b)
		}
	}
}

func TestChain(t *testing.T) {
	for _, s := range []string{"b64e b64d", "b32e b32d", "urle urld", "to_hex from_hex", "rev rev", "atbash atbash", "rot13 rot13", "rot:3 rot:-3", "xor:0x41 xor:A"} {
		v := run(t, Chain, Request{Input: "Abz /+🌲", Steps: strings.Fields(s)})
		if v["output"] != "Abz /+🌲" {
			t.Fatal(s, v)
		}
	}
	for k := range hashes() {
		v := run(t, Chain, Request{Input: "abc", Steps: []string{k}})
		if v["output"] != run(t, Hash, Request{Input: "abc"})[k] {
			t.Fatal(k)
		}
	}
	for _, op := range []string{"b64d", "unknown", "from_hex", "xor:0xZZ", "rot:X"} {
		if _, e := Chain(Request{Input: "?", Steps: []string{op}}); e == nil {
			t.Fatal(op)
		}
	}
	contains(t, run(t, Decode, Request{Input: "YWJj"}), "abc")
	contains(t, run(t, Decode, Request{Input: hex.EncodeToString(xor([]byte("the quick brown fox"), []byte("A"))), Mode: "hex"}), "0x41")
	contains(t, run(t, Decode, Request{Input: "ABC", Mode: "crib", Crib: "abc"}), "   ")
}

func TestBinary(t *testing.T) {
	for _, k := range []string{"flag{clear}", enc("CTF{code}"), hex.EncodeToString([]byte("HTB{hex}")), "flag%7Burl%7D"} {
		if len(hunt(k)) == 0 {
			t.Error(k)
		}
	}
	m := run(t, Inspect, Request{Data: enc("\xff\xd8\xffA\x00B\x00C\x00D\x00\xff\xd9tail")})
	contains(t, m, "JPEG", "ABCD")
	if m["trailing"] != 4 || len(m["entropy"].([]float64)) != 1 {
		t.Fatal(m)
	}
	if tail([]byte("IEND\xaeB\x60\x82!"), "PNG") != 1 {
		t.Fatal("png tail")
	}
	if _, e := Inspect(Request{Data: enc(strings.Repeat("x", 4194305))}); e == nil {
		t.Fatal("size")
	}
}

func TestDev(t *testing.T) {
	contains(t, run(t, JWT, Request{Input: "e30.eyJleHAiOjF9.x"}), "expired")
	contains(t, run(t, Time, Request{Input: "1970-01-01T02:00:00+02:00"}), `"unix":0`)
	contains(t, run(t, Time, Request{Input: "1700000000000"}), "2023-11-14")
	contains(t, run(t, Diff, Request{Input: "a\nb", Other: "a\nc"}), "- b", "+ c")
	contains(t, run(t, Hash, Request{Input: "abc", Expected: "900150983CD24FB0D6963F7D28E17F72"}), `"match":true`)
	if run(t, JSON, Request{Input: "[ 99 ]", Mode: "minify"})["output"] != "[99]" {
		t.Fatal("minify")
	}
	if run(t, JSON, Request{Input: "{", Mode: "validate"})["valid"] != false {
		t.Fatal("validation")
	}
	for _, f := range []Handler{Time, JWT, JSON} {
		if _, e := f(Request{Input: "invalid"}); e == nil {
			t.Fatal("accepted invalid input")
		}
	}
}

func TestDisk(t *testing.T) {
	root := t.TempDir()
	prefix := strings.Repeat("a", 4096)
	for name, s := range map[string]string{"a.txt": "b", "b.txt": "b", "c.txt": "c"} {
		ok(t, os.WriteFile(filepath.Join(root, name), []byte(prefix+s), 0600))
	}
	q := Request{Path: root}
	if run(t, Duplicates, q)["potential_bytes"] != int64(4097) {
		t.Fatal("full hash")
	}
	if run(t, Disk, q)["bytes"] != int64(4097*3) {
		t.Fatal("size")
	}
	if _, e := Disk(Request{}); e == nil {
		t.Fatal("empty path")
	}
}

func TestLogs(t *testing.T) {
	var b bytes.Buffer
	z := gzip.NewWriter(&b)
	_, e := z.Write([]byte("{\"level\":\"error\",\"msg\":\"bad 123\",\"status\":500}\nlevel=info status=200\n"))
	ok(t, e)
	ok(t, z.Close())
	contains(t, run(t, Logs, Request{Data: enc(b.String())}), "bad #", "500", "200", "0.5")
	contains(t, run(t, Forensics, Request{Input: "127.0.0.1 /../../etc/passwd sqlmap %3Cscript%3E ;id UNION+SELECT " + enc("flag{hidden}")}), "127.0.0.1", "flag{hidden}", "SQLi", "LFI", "CMDi", "XSS", "scanner")
}

func TestSecurity(t *testing.T) {
	t.Setenv("PATH", t.TempDir())
	for _, s := range []string{"(a+)+$", "(a|aa)*"} {
		if run(t, Regex, Request{Input: s})["risk"] != true {
			t.Fatal(s)
		}
	}
	contains(t, run(t, Ignore, Request{Input: "dist/\n!dist/a\n*.env", Other: "*.env", Target: "dist/a"}), "!dist/a", `"ignored":true`)
	var b bytes.Buffer
	w := zip.NewWriter(&b)
	ok(t, w.SetComment("note"))
	for i := 0; i < 2; i++ {
		h := &zip.FileHeader{Name: "../secret"}
		h.SetMode(os.ModeSymlink | 0777)
		f, e := w.CreateHeader(h)
		ok(t, e)
		_, e = f.Write([]byte("flag{inside}"))
		ok(t, e)
	}
	ok(t, w.Close())
	contains(t, run(t, Archive, Request{Data: enc(b.String() + "abc")}), "note", "unsafe path", "link", "shadowed duplicate", "flag{inside}", `"trailing":3`)
	b.Reset()
	z := gzip.NewWriter(&b)
	tw := tar.NewWriter(z)
	ok(t, tw.WriteHeader(&tar.Header{Name: "file", Size: 7}))
	_, e := tw.Write([]byte("flag{x}"))
	ok(t, e)
	ok(t, tw.Close())
	ok(t, z.Close())
	contains(t, run(t, Archive, Request{Data: enc(b.String())}), "TAR", "flag{x}")
}

func TestProbeAndSystem(t *testing.T) {
	s := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	defer s.Close()
	for _, v := range []string{s.URL, "tcp://" + s.Listener.Addr().String(), "dns://127.0.0.1", "file:."} {
		m, e := ProbeContext(context.Background(), Request{Target: v, Samples: 3})
		ok(t, e)
		if m["success_rate"] != 1. || m["p95_ms"] != m["max_ms"] {
			t.Fatal(m)
		}
	}
	m, e := ProbeContext(context.Background(), Request{Target: "bad"})
	ok(t, e)
	if m["success_rate"] != 0. {
		t.Fatal(m)
	}
	contains(t, System(), "heap", "rss", "reproof")
	contains(t, Ports(), "ports")
	p := netstat("TCP 0.0.0.0:123 0.0.0.0:0 LISTENING 12\nUDP [::]:53 *:* 123\nTCP garbage\n")
	if len(p) != 2 || p[1].Port != 53 {
		t.Fatal(p)
	}
}
