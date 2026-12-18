package tools

import (
	"bytes"
	"compress/gzip"
	"encoding/ascii85"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"io"
	"math/big"
	"slices"
	"strings"
	"unicode/utf8"
)

type ClassicRequest struct{ Input, Algorithm, Mode, Format, Key string }

const bitcoin = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

func base58(s string, decode bool) (string, error) {
	if len(s) > 16384 || (!decode && len(s) > 12000) {
		return "", fmt.Errorf("Base58 limit is 12000 input bytes or 16384 encoded digits")
	}
	var n, d big.Int
	radix := big.NewInt(58)
	if decode {
		for _, r := range s {
			i := strings.IndexRune(bitcoin, r)
			if i < 0 {
				return "", fmt.Errorf("invalid Base58 digit")
			}
			n.Mul(&n, radix).Add(&n, d.SetInt64(int64(i)))
		}
		return strings.Repeat("\x00", len(s)-len(strings.TrimLeft(s, "1"))) + string(n.Bytes()), nil
	}
	n.SetBytes([]byte(s))
	b := []byte{}
	for n.Sign() > 0 {
		n.QuoRem(&n, radix, &d)
		b = append(b, bitcoin[d.Int64()])
	}
	for i, j := 0, len(b)-1; i < j; i, j = i+1, j-1 {
		b[i], b[j] = b[j], b[i]
	}
	return strings.Repeat("1", len(s)-len(strings.TrimLeft(s, "\x00"))) + string(b), nil
}

func codeWords(s, alphabet, words string, decode bool) (string, error) {
	codes := strings.Fields(words)
	var out strings.Builder
	if decode {
		lookup := map[string]byte{"/": ' '}
		for i, c := range codes {
			lookup[strings.ToUpper(c)] = alphabet[i]
		}
		if _, nato := lookup["ALFA"]; nato {
			lookup["ALPHA"] = 'A'
			lookup["JULIET"] = 'J'
		}
		for _, word := range strings.Fields(strings.ToUpper(s)) {
			c, ok := lookup[word]
			if !ok {
				return "", fmt.Errorf("unknown code %q", word)
			}
			out.WriteByte(c)
		}
	} else {
		for _, r := range strings.ToUpper(s) {
			if out.Len() > 0 {
				out.WriteByte(' ')
			}
			if strings.ContainsRune(" \t\r\n", r) {
				out.WriteByte('/')
				continue
			}
			i := strings.IndexRune(alphabet, r)
			if i < 0 {
				return "", fmt.Errorf("unsupported character %q", r)
			}
			out.WriteString(codes[i])
		}
	}
	return out.String(), nil
}

func braille(s string, decode bool) (string, error) {
	const letters = "abcdefghijklmnopqrstuvwxyz,;:.!?'-"
	cells := []rune("⠁⠃⠉⠙⠑⠋⠛⠓⠊⠚⠅⠇⠍⠝⠕⠏⠟⠗⠎⠞⠥⠧⠺⠭⠽⠵⠂⠆⠒⠲⠖⠦⠄⠤")
	var b strings.Builder
	number, capital := false, false
	for _, r := range s {
		if strings.ContainsRune(" \n\t\r", r) {
			b.WriteRune(r)
			number = false
			continue
		}
		if decode {
			switch r {
			case '⠠':
				capital = true
				number = false
				continue
			case '⠼':
				number = true
				continue
			case '⠰':
				number = false
				continue
			}
			i := slices.Index(cells, r)
			if i < 0 {
				return "", fmt.Errorf("unknown Braille cell")
			}

			c := letters[i]
			if number && i < 10 {
				c = "1234567890"[i]
			} else {
				number = false
			}
			if capital && c >= 'a' {
				c -= 32
				capital = false
			}
			b.WriteByte(c)
		} else {
			if r >= '0' && r <= '9' {
				if !number {
					b.WriteRune('⠼')
				}
				number = true
				b.WriteRune(cells[(r-'0'+9)%10])
				continue
			}
			if number && r >= 'a' && r <= 'j' {
				b.WriteRune('⠰')
			}
			number = false
			if r >= 'A' && r <= 'Z' {
				r += 32
				b.WriteRune('⠠')
			}
			i := strings.IndexRune(letters, r)
			if i < 0 {
				return "", fmt.Errorf("unsupported character %q", r)
			}
			b.WriteRune(cells[i])
		}
	}
	return b.String(), nil
}

func classicTransform(q ClassicRequest) (string, error) {
	s := q.Input
	decode := q.Mode == "decode"
	if !decode && q.Mode != "encode" && q.Mode != "" {
		return "", fmt.Errorf("expected encode or decode")
	}
	const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
	switch q.Algorithm {
	case "morse":
		return codeWords(s, alphabet+".,?'!/()&:;=+-_\"$@", ".- -... -.-. -.. . ..-. --. .... .. .--- -.- .-.. -- -. --- .--. --.- .-. ... - ..- ...- .-- -..- -.-- --.. ----- .---- ..--- ...-- ....- ..... -.... --... ---.. ----. .-.-.- --..-- ..--.. .----. -.-.-- -..-. -.--. -.--.- .-... ---... -.-.-. -...- .-.-. -....- ..--.- .-..-. ...-..- .--.-.", decode)
	case "nato":
		return codeWords(s, alphabet, "Alfa Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliett Kilo Lima Mike November Oscar Papa Quebec Romeo Sierra Tango Uniform Victor Whiskey X-ray Yankee Zulu Zero One Two Three Four Five Six Seven Eight Nine", decode)
	case "braille":
		return braille(s, decode)
	case "base58":
		return base58(s, decode)
	case "base85":
		if decode {
			b := make([]byte, 4*len(s)+4)
			n, _, e := ascii85.Decode(b, []byte(s), true)
			return string(b[:n]), e
		}
		b := make([]byte, ascii85.MaxEncodedLen(len(s)))
		return string(b[:ascii85.Encode(b, []byte(s))]), nil
	case "vigenere":
		key := strings.ToUpper(q.Key)
		if key == "" || strings.Trim(key, alphabet[:26]) != "" {
			return "", fmt.Errorf("use an A–Z key")
		}
		b := []byte(s)
		j := 0
		for i, c := range b {
			a := byte('A')
			if c >= 'a' {
				a = 'a'
			}
			if c < a || c >= a+26 {
				continue
			}
			shift := key[j%len(key)] - 'A'
			if decode {
				shift = 26 - shift
			}
			b[i] = a + (c-a+shift)%26
			j++
		}
		return string(b), nil
	case "gzip":
		if q.Format != "" && q.Format != "hex" && q.Format != "base64" {
			return "", fmt.Errorf("expected base64 or hex")
		}
		if decode {
			var data []byte
			var e error
			if q.Format == "hex" {
				data, e = hex.DecodeString(strings.TrimSpace(s))
			} else {
				data, e = base64.StdEncoding.DecodeString(strings.TrimSpace(s))
			}
			if e != nil {
				return "", e
			}
			z, e := gzip.NewReader(bytes.NewReader(data))
			if e != nil {
				return "", e
			}
			defer z.Close()
			b, e := io.ReadAll(io.LimitReader(z, (4<<20)+1))
			if len(b) > 4<<20 {
				return "", fmt.Errorf("gzip output exceeds 4 MiB")
			}
			return string(b), e
		}
		var buf bytes.Buffer
		z := gzip.NewWriter(&buf)
		if _, e := z.Write([]byte(s)); e != nil {
			return "", e
		}
		if e := z.Close(); e != nil {
			return "", e
		}
		if q.Format == "hex" {
			return hex.EncodeToString(buf.Bytes()), nil
		}
		return base64.StdEncoding.EncodeToString(buf.Bytes()), nil
	}
	return "", fmt.Errorf("unknown algorithm")
}

func Classic(q ClassicRequest) (M, error) {
	out, e := classicTransform(q)
	if e != nil {
		return nil, e
	}
	if !utf8.ValidString(out) {
		return M{"output": hex.EncodeToString([]byte(out)), "warnings": []string{"Binary output shown as hex"}}, nil
	}
	return M{"output": out}, nil
}
