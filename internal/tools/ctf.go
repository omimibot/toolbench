package tools

import (
	"bytes"
	"encoding/base32"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"math"
	"net/url"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
)

func xor(b, key []byte) []byte {
	out := make([]byte, len(b))
	for i, v := range b {
		out[i] = v ^ key[i%len(key)]
	}
	return out
}

func transform(s, step string) (string, error) {
	op, arg, _ := strings.Cut(step, ":")
	b := []byte(s)
	switch op {
	case "b58e", "b58d", "b85e", "b85d", "morse_e", "morse_d", "gzip_e", "gzip_d", "nato_e", "nato_d":
		algorithm := strings.TrimSuffix(op[:len(op)-1], "_")
		if algorithm == "b58" || algorithm == "b85" {
			algorithm = "base" + algorithm[1:]
		}
		mode := "encode"
		if strings.HasSuffix(op, "d") {
			mode = "decode"
		}
		return classicTransform(ClassicRequest{Input: s, Algorithm: algorithm, Mode: mode, Format: arg})
	case "b64e":
		return base64.StdEncoding.EncodeToString(b), nil
	case "b64d":
		v, e := base64.RawStdEncoding.DecodeString(strings.TrimRight(strings.TrimSpace(s), "="))
		return string(v), e
	case "b32e":
		return base32.StdEncoding.EncodeToString(b), nil
	case "b32d":
		v, e := base32.StdEncoding.WithPadding(base32.NoPadding).DecodeString(strings.TrimRight(strings.ToUpper(strings.TrimSpace(s)), "="))
		return string(v), e
	case "to_hex":
		return hex.EncodeToString(b), nil
	case "from_hex":
		v, e := hex.DecodeString(strings.Join(strings.Fields(s), ""))
		return string(v), e
	case "urle":
		return url.QueryEscape(s), nil
	case "urld":
		return url.QueryUnescape(s)
	case "rev":
		v := []rune(s)
		slices.Reverse(v)
		return string(v), nil
	case "rot", "rot13", "atbash":
		n := 13
		if op == "rot" {
			v, e := strconv.Atoi(arg)
			if e != nil {
				return "", e
			}
			n = v%26 + 26
		}
		for i, v := range b {
			a := byte('a')
			if v < 'a' {
				a = 'A'
			}
			if v >= a && v < a+26 {
				if op == "atbash" {
					b[i] = a + 25 - (v - a)
				} else {
					b[i] = a + byte((int(v-a)+n)%26)
				}
			}
		}
		return string(b), nil
	case "xor":
		key := []byte(arg)
		if strings.HasPrefix(arg, "0x") {
			var e error
			key, e = hex.DecodeString(arg[2:])
			if e != nil {
				return "", e
			}
		}
		if len(key) > 0 {
			return string(xor(b, key)), nil
		}
	default:
		if h := hashes()[strings.ReplaceAll(strings.ToLower(op), "-", "")]; h != nil {
			h.Write(b)
			return fmt.Sprintf("%x", h.Sum(nil)), nil
		}
	}
	return "", fmt.Errorf("invalid operation %q", op)
}

func Chain(r Request) (M, error) {
	s := r.Input
	if len(r.Steps) > 64 {
		return nil, fmt.Errorf("too many operations")
	}
	for _, step := range r.Steps {
		v, e := transform(s, step)
		if e != nil {
			return nil, e
		}
		if len(v) > 4<<20 {
			return nil, fmt.Errorf("output too large")
		}
		s = v
	}
	return M{"output": s}, nil
}

type candidate struct {
	Key, Text string
	Score     int
}

func score(b []byte) int {
	n := 0
	for _, c := range b {
		switch {
		case strings.ContainsRune(" etaoinshrdluETAOIN", rune(c)):
			n += 3
		case c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z':
			n += 2
		case c >= 32 && c <= 126 || c == '\n':
			n++
		default:
			n -= 5
		}
	}
	return n
}

func Decode(r Request) (M, error) {
	s := r.Input
	if len(s) > 65536 {
		return nil, fmt.Errorf("decode limit is 64 KiB")
	}
	if r.Mode == "hex" || r.Mode == "brute" || r.Mode == "crib" {
		if r.Mode == "hex" {
			v, e := transform(s, "from_hex")
			if e != nil {
				return nil, e
			}
			s = v
		}
		var a []candidate
		b := []byte(s)
		if len(b) == 0 {
			return nil, fmt.Errorf("empty ciphertext")
		}
		if r.Crib != "" {
			c := []byte(r.Crib)
			if len(c) > len(b) || len(c) > 256 {
				return nil, fmt.Errorf("crib must fit and be at most 256 bytes")
			}
			for i := 0; i <= len(b)-len(c); i++ {
				v := xor(b[i:i+len(c)], c)
				a = append(a, candidate{strconv.Itoa(i), string(v), score(v)})
			}
		} else {
			for i := 0; i < 256; i++ {
				v := xor(b, []byte{byte(i)})
				a = append(a, candidate{fmt.Sprintf("0x%02x", i), string(v), score(v)})
			}
		}
		sort.SliceStable(a, func(i, j int) bool { return a[i].Score > a[j].Score })
		return M{"candidates": a[:min(10, len(a))]}, nil
	}
	m := M{}
	for _, op := range strings.Fields("from_hex b64d b32d urld rot13 atbash rev") {
		if v, e := transform(s, op); e == nil && v != s && score([]byte(v)) > 0 {
			m[op] = v
		}
	}
	return M{"candidates": m}, nil
}

var flagPattern = regexp.MustCompile(`(?i)[a-z0-9_]{0,24}(?:flag|ctf|htb|thm|picoctf)\{[^{}\r\n]{1,200}\}`)
var encoded = regexp.MustCompile(`[A-Za-z0-9+/]{8,}={0,2}`)

func hunt(s string) []string {
	seen := map[string]bool{}
	out := []string{}
	add := func(t string) {
		for _, f := range flagPattern.FindAllString(t, 32) {
			if !seen[f] && len(out) < 64 {
				seen[f] = true
				out = append(out, f)
			}
		}
	}
	add(s)
	if strings.Contains(s, "%") {
		t, _ := url.QueryUnescape(s)
		add(t)
		s += " " + t
	}
	for _, v := range encoded.FindAllString(s, 4096) {
		if len(v) > 65536 {
			continue
		}
		b, _ := base64.RawStdEncoding.DecodeString(strings.TrimRight(v, "="))
		add(string(b))
		b, _ = hex.DecodeString(v)
		add(string(b))
	}
	return out
}

func magic(b []byte) string {
	for _, p := range [][2]string{
		{"\x89PNG\r\n\x1a\n", "PNG"},
		{"\xff\xd8\xff", "JPEG"},
		{"PK\x03\x04", "ZIP"},
		{"PK\x05\x06", "ZIP"},
		{"\x1f\x8b", "GZIP"},
		{"\x7fELF", "ELF"},
		{"MZ", "PE"},
		{"%PDF", "PDF"},
		{"SQLite format 3", "SQLite"},
		{"GIF8", "GIF"},
		{"BM", "BMP"},
		{"7z\xbc\xaf\x27\x1c", "7Z"},
		{"Rar!", "RAR"},
		{"BZh", "BZIP2"},
		{"\xfd7zXZ", "XZ"},
		{"RIFF", "RIFF"},
		{"OggS", "OGG"},
		{"fLaC", "FLAC"},
		{"\x00asm", "WASM"},
	} {
		if bytes.HasPrefix(b, []byte(p[0])) {
			return p[1]
		}
	}
	if len(b) >= 262 && string(b[257:262]) == "ustar" {
		return "TAR"
	}
	return "unknown"
}

func tail(b []byte, k string) int {
	end := 0
	switch k {
	case "PNG":
		if i := bytes.Index(b, []byte("IEND\xaeB\x60\x82")); i >= 0 {
			end = i + 8
		}
	case "JPEG":
		if i := bytes.LastIndex(b, []byte{255, 217}); i >= 0 {
			end = i + 2
		}
	case "ZIP":
		if i := bytes.LastIndex(b, []byte("PK\x05\x06")); i >= 0 && i+22 <= len(b) {
			end = i + 22 + int(binary.LittleEndian.Uint16(b[i+20:]))
		}
	}
	if end <= 0 || end > len(b) {
		return 0
	}
	return len(b) - end
}

var ascii = regexp.MustCompile(`[ -~]{4,512}`)
var wide = regexp.MustCompile(`(?:[ -~]\x00){4,256}`)

func Inspect(r Request) (M, error) {
	b, e := read(r)
	if e != nil {
		return nil, e
	}
	k := magic(b)
	var ent []float64
	block := max(256, (len(b)+1023)/1024)
	for i := 0; i < len(b); i += block {
		v := b[i:min(i+block, len(b))]
		var freq [256]int
		for _, c := range v {
			freq[c]++
		}
		h := 0.
		for _, n := range freq {
			if n > 0 {
				p := float64(n) / float64(len(v))
				h -= p * math.Log2(p)
			}
		}
		ent = append(ent, h)
	}
	text := string(b)
	w := []string{}
	for _, v := range wide.FindAll(b, 200) {
		w = append(w, string(bytes.ReplaceAll(v, []byte{0}, nil)))
	}
	return M{"magic": k, "bytes": len(b), "trailing": tail(b, k), "entropy": ent, "block": block, "ascii": ascii.FindAllString(text, 200), "utf16le": w, "flags": append(hunt(text), hunt(strings.Join(w, " "))...)}, nil
}
