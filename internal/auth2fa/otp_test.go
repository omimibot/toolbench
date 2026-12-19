package auth2fa

import (
	"encoding/base64"
	"reflect"
	"strings"
	"testing"
)

func TestRFC4226(t *testing.T) {
	a := Account{Name: "test", Kind: "hotp", Secret: []byte("12345678901234567890")}
	if a.Validate() != nil {
		t.Fatal()
	}
	for i, w := range strings.Fields("755224 287082 359152 969429 338314 254676 287922 162583 399871 520489") {
		a.Counter = uint64(i)
		if a.Code(0) != w {
			t.Fatal(i)
		}
	}
}

func TestRFC6238(t *testing.T) {
	for i, w := range []string{"94287082 07081804 14050471 89005924 69279037 65353130", "46119246 68084774 67062674 91819424 90698825 77737706", "90693936 25091201 99943326 93441116 38618901 47863826"} {
		a := Account{Name: "test", Digits: 8, Algorithm: []string{"SHA1", "SHA256", "SHA512"}[i], Secret: []byte(strings.Repeat("1234567890", 7)[:[]int{20, 32, 64}[i]])}
		if a.Validate() != nil {
			t.Fatal()
		}
		for j, x := range []int64{59, 1111111109, 1111111111, 1234567890, 2000000000, 20000000000} {
			if a.Code(x) != strings.Fields(w)[j] {
				t.Fatal(i, x)
			}
		}
	}
}

func TestURI(t *testing.T) {
	for _, s := range []string{"steam://player?shared_secret=MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=", "otpauth://totp/Steam:user?encoder=steam&secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "otpauth://hotp/X:a%2Fb?secret=MZXW6&counter=41&digits=7", "otpauth://totp/test?secret=MZXW6&period=60&algorithm=SHA256", "otpauth://totp/Steam:test?secret=MZXW6"} {
		a, e := Parse(s)
		if e != nil {
			t.Fatal(e)
		}
		if a.Kind == "steam" {
			for x, w := range map[int64]string{0: "GG5F5", 59: "PV9M4", 1234567890: "VHHQY"} {
				if a.Code(x) != w {
					t.Fatal(x)
				}
			}
		}
		if a.Issuer == "Steam" && a.Kind == "totp" && !a.SuggestSteam {
			t.Fatal("suggestion")
		}
		b, e := Parse(a.URI())
		if e != nil || !reflect.DeepEqual(a, b) {
			t.Fatal(a, b, e)
		}
	}
}

const prefix = "otpauth-migration://offline?data="

func TestPreview(t *testing.T) {
	a, e := Preview(prefix + "ChAKBDEyMzQSBkdvb2dsZTAC")
	if e != nil || len(a) != 1 || a[0].Name != "Google" {
		t.Fatal(e)
	}
	for _, s := range []string{"", "otpauth://totp/x?secret=!!", "otpauth://hotp/x?secret=MZXW6", "otpauth://totp/a?secret=MZXW6&digits=9", prefix + "!", strings.Repeat("x", 100001)} {
		if _, e := Preview(s); e == nil {
			t.Fatal(s)
		}
	}
	for _, b := range []string{"\x0a\x80", strings.Repeat("\xff", 11), "\x0a\x81\x20", "\x0a\x01\x00", "\x0a\x02\x30\x02", strings.Repeat("\x0a\x10\x0a\x041234\x12\x06Google\x30\x02", 101), strings.Repeat("x", 65537)} {
		if _, e := Preview(prefix + base64.RawURLEncoding.EncodeToString([]byte(b))); e == nil {
			t.Fatal("invalid accepted")
		}
	}
}

func FuzzPreview(f *testing.F) {
	f.Add("otpauth://totp/x?secret=MZXW6")
	f.Add("\x0a\x10\x0a\x041234\x12\x06Google\x30\x02")
	f.Fuzz(func(t *testing.T, s string) {
		Preview(s)
		if len(s) < 70000 {
			Preview(prefix + base64.RawURLEncoding.EncodeToString([]byte(s)))
		}
	})
}
func TestInvalidCode(t *testing.T) {
	if (Account{}).Code(0) != "" || (Account{Kind: "hotp", Digits: 11}).Code(0) != "" {
		t.Fatal("invalid account")
	}
}
