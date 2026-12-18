package tools

import (
	"bytes"
	"crypto/md5"
	"crypto/sha1"
	"crypto/sha256"
	"crypto/sha512"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"hash"
	"hash/crc32"
	"io"
	"os"
	"strconv"
	"strings"
	"time"
)

type M = map[string]any
type Request struct {
	Length, Count                                          int
	Input, Other, Path, Data, Target, Mode, Expected, Crib string
	Steps                                                  []string
	Samples                                                int
}
type Handler func(Request) (M, error)

func open(r Request) (io.ReadCloser, error) {
	if r.Path != "" {
		s, e := os.Stat(r.Path)
		if e != nil {
			return nil, e
		}
		if !s.Mode().IsRegular() {
			return nil, errors.New("expected regular file")
		}
		return os.Open(r.Path)
	}
	if r.Data != "" {
		return io.NopCloser(base64.NewDecoder(base64.StdEncoding, strings.NewReader(r.Data))), nil
	}
	return io.NopCloser(strings.NewReader(r.Input)), nil
}

func read(r Request) ([]byte, error) {
	f, e := open(r)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	n := int64(4 << 20)
	if r.Path != "" {
		n = 64 << 20
	}
	b, e := io.ReadAll(io.LimitReader(f, n+1))
	if int64(len(b)) > n {
		return nil, fmt.Errorf("input exceeds %d bytes", n)
	}
	return b, e
}

func JWT(r Request) (M, error) {
	p := strings.Split(strings.TrimSpace(r.Input), ".")
	if len(p) != 3 {
		return nil, errors.New("expected three JWT segments")
	}
	m := M{"expiry": "unspecified", "signature": "unverified"}
	for i, k := range []string{"header", "payload"} {
		b, e := base64.RawURLEncoding.DecodeString(strings.TrimRight(p[i], "="))
		if e != nil {
			return nil, e
		}
		var v M
		if e = json.Unmarshal(b, &v); e != nil || v == nil {
			return nil, errors.New("invalid JWT " + k)
		}
		m[k] = v
		if i == 1 {
			if x, ok := v["exp"].(float64); ok {
				m["expiry"] = "current"
				if x <= float64(time.Now().Unix()) {
					m["expiry"] = "expired"
				}
			}
		}
	}
	return m, nil
}

func JSON(r Request) (M, error) {
	var b bytes.Buffer
	var e error
	if r.Mode == "validate" {
		return M{"valid": json.Valid([]byte(r.Input))}, nil
	}
	if r.Mode == "minify" {
		e = json.Compact(&b, []byte(r.Input))
	} else {
		e = json.Indent(&b, bytes.TrimSpace([]byte(r.Input)), "", "  ")
	}
	return M{"output": b.String()}, e
}

func Time(r Request) (M, error) {
	s := strings.TrimSpace(r.Input)
	t := time.Now()
	var e error
	if s != "" {
		if n, err := strconv.ParseInt(s, 10, 64); err == nil {
			t = time.Unix(n, 0)
			if len(strings.TrimPrefix(s, "-")) >= 13 {
				t = time.UnixMilli(n)
			}
		} else {
			for _, l := range []string{time.RFC3339Nano, "2006-01-02T15:04:05Z0700", "2006-01-02T15:04:05", "2006-01-02T15:04", time.DateTime, time.DateOnly} {
				t, e = time.Parse(l, s)
				if e == nil {
					break
				}
			}
		}
	}
	return M{"unix": t.Unix(), "milliseconds": t.UnixMilli(), "utc": t.UTC().Format(time.RFC3339Nano)}, e
}

func hashes() map[string]hash.Hash {
	return map[string]hash.Hash{"md5": md5.New(), "sha1": sha1.New(), "sha256": sha256.New(), "sha512": sha512.New(), "crc32": crc32.NewIEEE()}
}

func Hash(r Request) (M, error) {
	f, e := open(r)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	h := hashes()
	var w []io.Writer
	for _, v := range h {
		w = append(w, v)
	}
	if _, e = io.Copy(io.MultiWriter(w...), f); e != nil {
		return nil, e
	}
	m := M{}
	if r.Expected != "" {
		m["match"] = false
	}
	for k, v := range h {
		s := fmt.Sprintf("%x", v.Sum(nil))
		m[k] = s
		if strings.EqualFold(strings.TrimSpace(r.Expected), s) {
			m["match"] = true
		}
	}
	return m, nil
}

func Diff(r Request) (M, error) {
	split := func(s string) []string {
		if s == "" {
			return nil
		}
		return strings.Split(strings.ReplaceAll(s, "\r\n", "\n"), "\n")
	}
	a, b := split(r.Input), split(r.Other)
	n, m := len(a), len(b)
	if (n+1)*(m+1) > 4000000 || n+m > 50000 {
		return nil, errors.New("too many lines for LCS")
	}
	d := make([]int32, (n+1)*(m+1))
	idx := func(i, j int) int { return i*(m+1) + j }
	for i := n - 1; i >= 0; i-- {
		for j := m - 1; j >= 0; j-- {
			if a[i] == b[j] {
				d[idx(i, j)] = 1 + d[idx(i+1, j+1)]
			} else {
				d[idx(i, j)] = max(d[idx(i+1, j)], d[idx(i, j+1)])
			}
		}
	}
	var out []string
	for i, j := 0, 0; i < n || j < m; {
		if i < n && j < m && a[i] == b[j] {
			out = append(out, "  "+a[i])
			i++
			j++
		} else if i < n && (j == m || d[idx(i+1, j)] >= d[idx(i, j+1)]) {
			out = append(out, "- "+a[i])
			i++
		} else {
			out = append(out, "+ "+b[j])
			j++
		}
	}
	return M{"output": strings.Join(out, "\n")}, nil
}
