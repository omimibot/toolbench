package auth2fa

import (
	"encoding/binary"
	"net/url"
	"strings"
)

type wire []byte

func (w *wire) number() (uint64, error) {
	v, n := binary.Uvarint(*w)
	if n <= 0 || n > 1 && (*w)[n-1] == 0 {
		return 0, ErrInvalid
	}
	*w = (*w)[n:]
	return v, nil
}

func (w *wire) field() (uint64, uint64, []byte, error) {
	tag, e := w.number()
	if e != nil || tag < 8 || tag >= 1<<32 {
		return 0, 0, nil, ErrInvalid
	}
	var n uint64
	switch tag & 7 {
	case 0:
		v, e := w.number()
		return tag >> 3, v, nil, e
	case 2:
		n, e = w.number()
	case 1:
		n = 8
	case 5:
		n = 4
	default:
		return 0, 0, nil, ErrInvalid
	}
	if e != nil || n > 4096 || n > uint64(len(*w)) {
		return 0, 0, nil, ErrInvalid
	}
	p := (*w)[:n]
	*w = (*w)[n:]
	return tag >> 3, 0, p, nil
}

func migrationAccount(w wire) (Account, error) {
	var a Account
	seen := 0
	for len(w) > 0 {
		typ := w[0] & 7
		k, v, p, e := w.field()
		if e != nil {
			return a, e
		}
		if k > 7 {
			continue
		}
		if seen&(1<<k) != 0 || k <= 3 && typ != 2 || k > 3 && typ != 0 {
			return a, ErrInvalid
		}
		seen |= 1 << k
		switch k {
		case 1:
			a.Secret = p
		case 2:
			a.Name = string(p)
		case 3:
			a.Issuer = string(p)
		case 4:
			if v > 3 {
				return a, ErrInvalid
			}
			a.Algorithm = []string{"SHA1", "SHA1", "SHA256", "SHA512"}[v]
		case 5:
			if v > 2 {
				return a, ErrInvalid
			}
			if v == 2 {
				a.Digits = 8
			}
		case 6:
			if v == 1 {
				a.Kind = "hotp"
			} else if v == 2 {
				a.Kind = "totp"
			} else {
				return a, ErrInvalid
			}
		case 7:
			if v >= 1<<63 {
				return a, ErrInvalid
			}
			a.Counter = v
		}
	}
	if a.Kind == "" {
		return a, ErrInvalid
	}
	if a.Issuer != "" {
		a.Name = strings.TrimPrefix(a.Name, a.Issuer+":")
	}
	a.SuggestSteam = a.Kind == "totp" && strings.EqualFold(a.Issuer, "steam")
	err := a.Validate()
	return a, err
}

func Preview(s string) ([]Account, error) {
	if len(s) > 100000 {
		return nil, ErrInvalid
	}
	s = strings.TrimSpace(s)
	if !strings.HasPrefix(s, "otpauth-migration://") {
		a, e := Parse(s)
		if e != nil {
			return nil, e
		}
		return []Account{a}, nil
	}
	u, e := url.Parse(s)
	if e != nil || u.Host != "offline" || u.User != nil || u.Path != "" {
		return nil, ErrInvalid
	}
	q, e := url.ParseQuery(u.RawQuery)
	if e != nil || len(q["data"]) != 1 {
		return nil, ErrInvalid
	}
	b, e := decode64(strings.ReplaceAll(q.Get("data"), " ", "+"))
	if e != nil || len(b) > 65536 {
		return nil, ErrInvalid
	}
	w := wire(b)
	var out []Account
	for len(w) > 0 {
		typ := w[0] & 7
		k, _, p, e := w.field()
		if e != nil {
			return nil, e
		}
		if k == 1 {
			if typ != 2 || len(out) >= 100 {
				return nil, ErrInvalid
			}
			a, e := migrationAccount(p)
			if e != nil {
				return nil, e
			}
			out = append(out, a)
		} else if k <= 5 && typ != 0 {
			return nil, ErrInvalid
		}
	}
	if len(out) == 0 {
		return nil, ErrInvalid
	}
	return out, nil
}
