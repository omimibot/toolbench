package pdf

import (
	"bytes"
	"encoding/hex"
	"errors"
	"regexp"
	"strings"
	"unicode/utf16"
)

const MaxInspectBytes = 32 << 20

var (
	versionRE = regexp.MustCompile(`^%PDF-([0-9]\.[0-9])\b`)
	pageRE    = regexp.MustCompile(`/Type\s*/Page\b`)
	encryptRE = regexp.MustCompile(`/Encrypt\b`)
	infoRE    = regexp.MustCompile(`/Info\s*(?:([0-9]{1,10})\s+([0-9]{1,5})\s+R\b|<<)`)
	keyRE     = regexp.MustCompile(`/(Title|Author|Subject|Creator|Producer|CreationDate|ModDate)\s*([(<])`)
)

type Inspection struct {
	Version   string            `json:"version"`
	Pages     int               `json:"pages"`
	Encrypted bool              `json:"encrypted"`
	Bytes     int               `json:"bytes"`
	Info      map[string]string `json:"info"`
}

// Inspect examines visible PDF objects only. Compressed object streams can hide pages and metadata.
func Inspect(b []byte) (Inspection, error) {
	m := Inspection{Bytes: len(b), Info: map[string]string{}}
	v := versionRE.FindSubmatch(b)
	if len(b) > MaxInspectBytes || v == nil {
		return m, errors.New("expected a PDF up to 32 MiB")
	}
	m.Version = string(v[1])
	m.Encrypted = encryptRE.Match(b)
	for rest := b; ; m.Pages++ {
		match := pageRE.FindIndex(rest)
		if match == nil {
			break
		}
		rest = rest[match[1]:]
	}
	ref := infoRE.FindSubmatchIndex(b)
	if ref == nil || m.Encrypted {
		return m, nil
	}
	start := ref[1]
	if ref[2] >= 0 {
		obj := regexp.MustCompile(`\b` + string(b[ref[2]:ref[3]]) + `\s+` + string(b[ref[4]:ref[5]]) + `\s+obj\s*<<`).FindIndex(b)
		if obj == nil {
			return m, nil
		}
		start = obj[1]
	}
	dict := b[start:min(len(b), start+65536)]
	for len(dict) > 0 {
		k := keyRE.FindSubmatchIndex(dict)
		if k == nil || bytes.Contains(dict[:k[0]], []byte(">>")) {
			break
		}
		key := string(dict[k[2]:k[3]])
		val, n := pdfString(dict[k[4]:])
		if n == 0 {
			break
		}
		m.Info[key] = val
		dict = dict[k[4]+n:]
	}
	return m, nil
}

func pdfString(b []byte) (string, int) {
	var data []byte
	i := 1
	if b[0] == '<' {
		end := bytes.IndexByte(b, '>')
		if end < 0 {
			return "", 0
		}
		s := strings.Join(strings.Fields(string(b[1:end])), "")
		if len(s)%2 != 0 {
			s += "0"
		}
		var err error
		data, err = hex.DecodeString(s)
		if err != nil {
			return "", 0
		}
		i = end + 1
	} else {
		depth := 1
		for i < len(b) && depth > 0 {
			c := b[i]
			i++
			switch c {
			case '(':
				depth++
			case ')':
				depth--
				if depth == 0 {
					continue
				}
			case '\\':
				if i == len(b) {
					return "", 0
				}
				c = b[i]
				i++
				switch c {
				case '\r', '\n':
					if c == '\r' && i < len(b) && b[i] == '\n' {
						i++
					}
					continue
				case 'n':
					c = '\n'
				case 't':
					c = '\t'
				case 'r':
					c = '\r'
				case 'b':
					c = '\b'
				case 'f':
					c = '\f'
				default:
					if c >= '0' && c <= '7' {
						c -= '0'
						for j := 0; j < 2 && i < len(b) && b[i] >= '0' && b[i] <= '7'; j++ {
							c = c*8 + b[i] - '0'
							i++
						}
					}
				}
			}
			data = append(data, c)
		}
		if depth != 0 {
			return "", 0
		}
	}
	if bytes.HasPrefix(data, []byte{0xfe, 0xff}) {
		var units []uint16
		for j := 2; j+1 < len(data); j += 2 {
			units = append(units, uint16(data[j])<<8|uint16(data[j+1]))
		}
		return string(utf16.Decode(units)), i
	}
	return string(data), i
}
