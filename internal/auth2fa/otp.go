// Package auth2fa implements counter and time based authenticators.
package auth2fa

import (
	"crypto/hmac"
	"crypto/sha1"
	"crypto/sha256"
	"crypto/sha512"
	"encoding/base32"
	"encoding/base64"
	"encoding/binary"
	"errors"
	"fmt"
	"net/url"
	"strconv"
	"strings"
	"unicode/utf8"
)

type Account struct {
	ID           string `json:"id,omitempty"`
	Name         string `json:"name"`
	Issuer       string `json:"issuer"`
	Kind         string `json:"kind"`
	Algorithm    string `json:"algorithm"`
	Digits       int    `json:"digits"`
	Period       int    `json:"period"`
	Counter      uint64 `json:"counter,string"`
	Secret       []byte `json:"secret,omitempty"`
	SuggestSteam bool   `json:"suggestSteam,omitempty"`
}

var ErrInvalid = errors.New("invalid account, secret or authenticator URI")

func (a *Account) Validate() error {
	a.Name = strings.TrimSpace(a.Name)
	a.Issuer = strings.TrimSpace(a.Issuer)
	if a.Name == "" || len(a.Name)+len(a.Issuer) > 512 || !utf8.ValidString(a.Name+a.Issuer) || strings.Contains(a.Issuer, ":") || len(a.Secret) == 0 || len(a.Secret) > 512 {
		return ErrInvalid
	}
	if a.Kind == "" {
		a.Kind = "totp"
	}
	if a.Algorithm == "" {
		a.Algorithm = "SHA1"
	}
	a.Algorithm = strings.ToUpper(a.Algorithm)
	if a.Period == 0 {
		a.Period = 30
	}
	if a.Digits == 0 {
		a.Digits = 6
	}
	if a.Kind == "steam" {
		a.Algorithm = "SHA1"
		a.Period = 30
		a.Digits = 5
		a.SuggestSteam = false
		return nil
	}
	if a.Kind != "hotp" && a.Kind != "totp" || a.Digits < 6 || a.Digits > 8 || a.Period < 1 || a.Period > 86400 || a.Algorithm != "SHA1" && a.Algorithm != "SHA256" && a.Algorithm != "SHA512" {
		return ErrInvalid
	}
	return nil
}

func DecodeSecret(s, encoding string) ([]byte, error) {
	s = strings.ReplaceAll(strings.TrimSpace(s), " ", "")
	if len(s) > 1024 {
		return nil, ErrInvalid
	}
	if encoding == "base64" {
		return decode64(s)
	}
	if encoding != "" && encoding != "base32" {
		return nil, ErrInvalid
	}
	enc := base32.StdEncoding
	if !strings.Contains(s, "=") {
		enc = enc.WithPadding(base32.NoPadding)
	}
	b, e := enc.DecodeString(strings.ToUpper(s))
	if e != nil || len(b) == 0 || enc.EncodeToString(b) != strings.ToUpper(s) {
		return nil, ErrInvalid
	}
	return b, nil
}

func decode64(s string) ([]byte, error) {
	s = strings.NewReplacer("-", "+", "_", "/").Replace(s)
	enc := base64.StdEncoding.Strict()
	if !strings.Contains(s, "=") {
		enc = enc.WithPadding(base64.NoPadding)
	}
	b, e := enc.DecodeString(s)
	if e != nil || len(b) == 0 {
		return nil, ErrInvalid
	}
	return b, nil
}

// Code uses the current stored counter for HOTP. Callers own counter persistence.
func (a Account) Code(unix int64) string {
	if a.Kind != "hotp" && a.Period <= 0 || a.Kind != "steam" && (a.Digits < 1 || a.Digits > 10) {
		return ""
	}
	counter := a.Counter
	if a.Kind != "hotp" {
		counter = uint64(unix) / uint64(a.Period)
	}
	h := sha1.New
	switch a.Algorithm {
	case "SHA256":
		h = sha256.New
	case "SHA512":
		h = sha512.New
	}
	mac := hmac.New(h, a.Secret)
	var b [8]byte
	binary.BigEndian.PutUint64(b[:], counter)
	mac.Write(b[:])
	sum := mac.Sum(nil)
	x := binary.BigEndian.Uint32(sum[sum[len(sum)-1]&15:]) & 0x7fffffff
	if a.Kind == "steam" {
		const alphabet = "23456789BCDFGHJKMNPQRTVWXY"
		var out [5]byte
		for i := range out {
			out[i] = alphabet[x%26]
			x /= 26
		}
		return string(out[:])
	}
	return fmt.Sprintf("%010d", x)[10-a.Digits:]
}

func (a Account) URI() string {
	label := url.PathEscape(a.Name)
	q := url.Values{"secret": {base32.StdEncoding.WithPadding(base32.NoPadding).EncodeToString(a.Secret)}}
	if a.Issuer != "" {
		label = url.PathEscape(a.Issuer) + ":" + label
		q.Set("issuer", a.Issuer)
	}
	kind := a.Kind
	if kind == "steam" {
		kind = "totp"
		q.Set("encoder", "steam")
	} else {
		if a.Algorithm != "SHA1" {
			q.Set("algorithm", a.Algorithm)
		}
		if a.Digits != 6 {
			q.Set("digits", strconv.Itoa(a.Digits))
		}
		if kind == "hotp" {
			q.Set("counter", strconv.FormatUint(a.Counter, 10))
		} else if a.Period != 30 {
			q.Set("period", strconv.Itoa(a.Period))
		}
	}
	return "otpauth://" + kind + "/" + label + "?" + q.Encode()
}

func Parse(s string) (Account, error) {
	var a Account
	if len(s) > 8192 {
		return a, ErrInvalid
	}
	u, e := url.Parse(strings.TrimSpace(s))
	if e != nil || u.User != nil || u.Fragment != "" {
		return a, ErrInvalid
	}
	q, e := url.ParseQuery(u.RawQuery)
	if e != nil {
		return a, ErrInvalid
	}
	for _, v := range q {
		if len(v) != 1 {
			return a, ErrInvalid
		}
	}
	a.Name = strings.TrimPrefix(u.Path, "/")
	a.Issuer = q.Get("issuer")
	secret, encoding := q.Get("secret"), q.Get("encoding")
	switch u.Scheme {
	case "steam":
		a.Kind = "steam"
		if a.Issuer == "" {
			a.Issuer = "Steam"
		}
		if q.Has("shared_secret") {
			secret = q.Get("shared_secret")
			encoding = "base64"
		}
		if secret == "" {
			secret = u.Host + u.Path
			a.Name = q.Get("account")

		} else if a.Name == "" {
			a.Name = u.Host
		}
		if a.Name == "" {
			a.Name = "Steam Guard"
		}
	case "otpauth":
		a.Kind = u.Host
		if a.Kind != "totp" && a.Kind != "hotp" {
			return a, ErrInvalid
		}
		if issuer, name, ok := strings.Cut(a.Name, ":"); ok {
			if a.Issuer != "" && issuer != a.Issuer {
				return a, ErrInvalid
			}
			a.Issuer = issuer
			a.Name = name
		}
		a.Algorithm = q.Get("algorithm")
		for key, dst := range map[string]*int{"period": &a.Period, "digits": &a.Digits} {
			if q.Has(key) {
				*dst, e = strconv.Atoi(q.Get(key))
				if e != nil || *dst <= 0 {
					return a, ErrInvalid
				}
			}
		}
		if a.Kind == "hotp" {
			a.Counter, e = strconv.ParseUint(q.Get("counter"), 10, 64)
			if e != nil {
				return a, ErrInvalid
			}
		}
		switch strings.ToLower(q.Get("encoder")) {
		case "steam":
			if a.Kind != "totp" {
				return a, ErrInvalid
			}
			a.Kind = "steam"
		case "":
			a.SuggestSteam = a.Kind == "totp" && strings.EqualFold(a.Issuer, "steam")
		case "totp":
			if a.Kind != "totp" {
				return a, ErrInvalid
			}
		default:
			return a, ErrInvalid
		}
	default:
		return a, ErrInvalid
	}
	if a.Kind == "steam" {
		secret = strings.ReplaceAll(secret, " ", "+")
		if encoding == "" {
			if _, err := DecodeSecret(secret, "base32"); err != nil {
				encoding = "base64"
			}
		}
	}
	a.Secret, e = DecodeSecret(secret, encoding)
	if e != nil {
		return a, ErrInvalid
	}
	err := a.Validate()
	return a, err
}
