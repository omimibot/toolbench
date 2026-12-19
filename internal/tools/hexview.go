package tools

import (
	"bytes"
	"encoding/hex"
	"fmt"
	"io"
	"strings"
)

type HexRequest struct {
	Input, Data, Path, Other, Search string
	OtherData                        string `json:"other_data"`
	OtherPath                        string `json:"other_path"`
	SearchMode                       string `json:"search_mode"`
	Offset, Length                   int
	Diff                             bool
}

func hexPage(r Request, offset, length int) ([]byte, int, error) {
	const limit = 64 << 20
	f, e := open(r)
	if e != nil {
		return nil, 0, e
	}
	defer f.Close()
	if s, ok := f.(io.ReadSeeker); ok {
		size, e := s.Seek(0, io.SeekEnd)
		if e != nil {
			return nil, 0, e
		}
		if size > limit {
			return nil, 0, fmt.Errorf("file exceeds 64 MiB")
		}
		if _, e = s.Seek(int64(offset), io.SeekStart); e != nil {
			return nil, 0, e
		}
		b, e := io.ReadAll(io.LimitReader(f, int64(length)))
		return b, int(size), e
	}
	reader := io.LimitReader(f, limit+1)
	n, e := io.Copy(io.Discard, io.LimitReader(reader, int64(offset)))
	if e != nil {
		return nil, 0, e
	}
	b, e := io.ReadAll(io.LimitReader(reader, int64(length)))
	if e != nil {
		return nil, 0, e
	}
	tail, e := io.Copy(io.Discard, reader)
	size := int(n+tail) + len(b)
	if size > limit {
		return nil, 0, fmt.Errorf("input exceeds 64 MiB")
	}
	return b, size, e
}

func HexView(q HexRequest) (M, error) {
	if q.Length == 0 {
		q.Length = 16384
	}
	if q.Offset < 0 || q.Offset > 64<<20 || q.Length < 1 || q.Length > 16384 {
		return nil, fmt.Errorf("invalid offset or length (1–16384 bytes)")
	}
	a, size, e := hexPage(Request{Input: q.Input, Data: q.Data, Path: q.Path}, q.Offset, q.Length)
	if e != nil {
		return nil, e
	}
	var out strings.Builder
	out.Grow((len(a) + 15) / 16 * 76)
	var asciiBuf [16]byte
	for i := 0; i < len(a); i += 16 {
		row := a[i:min(i+16, len(a))]
		ascii := asciiBuf[:len(row)]
		copy(ascii, row)
		for j, c := range ascii {
			if c < 32 || c > 126 {
				ascii[j] = '.'
			}
		}
		fmt.Fprintf(&out, "%08x: %- 47x  %s\n", q.Offset+i, row, ascii)
	}
	m := M{"output": out.String(), "size": size, "offset": q.Offset}
	if q.Search != "" {
		// A longer pattern cannot occur within even the largest page.
		var pattern []byte
		switch q.SearchMode {
		case "hex":
			if len(q.Search) > 64<<10 {
				return nil, fmt.Errorf("hex search exceeds 64 KiB")
			}
			pattern, e = hex.DecodeString(strings.Join(strings.Fields(q.Search), ""))
			if e != nil || len(pattern) == 0 {
				return nil, fmt.Errorf("expected hex byte pairs")
			}
		case "", "ascii":
			if len(q.Search) > len(a) {
				break
			}
			pattern = []byte(q.Search)
		default:
			return nil, fmt.Errorf("unknown search mode")
		}
		hits := []int{}
		for i := 0; len(pattern) > 0 && i+len(pattern) <= len(a); i++ {
			if bytes.Equal(a[i:i+len(pattern)], pattern) {
				hits = append(hits, q.Offset+i)
			}
		}
		m["matches"] = hits
	}
	if q.Diff || q.Other != "" || q.OtherData != "" || q.OtherPath != "" {
		b, n, e := hexPage(Request{Input: q.Other, Data: q.OtherData, Path: q.OtherPath}, q.Offset, q.Length)
		if e != nil {
			return nil, e
		}
		diff := []int{}
		for i := 0; i < max(len(a), len(b)); i++ {
			if i >= len(a) || i >= len(b) || a[i] != b[i] {
				diff = append(diff, q.Offset+i)
			}
		}
		m["differences"] = diff
		m["other_size"] = n
	}
	return m, nil
}
