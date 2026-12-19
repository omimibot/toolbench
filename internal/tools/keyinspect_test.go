package tools

import (
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/x509"
	"encoding/pem"
	"strings"
	"testing"
)

func TestKeyInspect(t *testing.T) {
	for _, mode := range []string{"selfsigned", "csr"} {
		c, e := CertGen(CertRequest{CommonName: "localhost", Mode: mode})
		if e != nil {
			t.Fatal(e)
		}
		d, e := KeyInspect(KeyInspectRequest{c["private_key"].(string), c["output"].(string)})
		if e != nil || d["match"] != true || d["fingerprint"] != d["other_fingerprint"] {
			t.Fatal(d, e)
		}
		pub, e := KeyInspect(KeyInspectRequest{Input: d["public_pem"].(string)})
		if e != nil || pub["fingerprint"] != d["fingerprint"] || pub["kind"] != "public" {
			t.Fatal(pub, e)
		}
		other, _ := Keygen(KeyRequest{"ecdsa"})
		d, e = KeyInspect(KeyInspectRequest{other["public_pem"].(string), c["output"].(string)})
		if e != nil || d["match"] != false {
			t.Fatal(d, e)
		}
	}
	r, e := rsa.GenerateKey(rand.Reader, 2048)
	if e != nil {
		t.Fatal(e)
	}
	k, _ := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	ec, _ := x509.MarshalECPrivateKey(k)
	for kind, data := range map[string][]byte{"RSA PRIVATE KEY": x509.MarshalPKCS1PrivateKey(r), "RSA PUBLIC KEY": x509.MarshalPKCS1PublicKey(&r.PublicKey), "EC PRIVATE KEY": ec} {
		d, e := KeyInspect(KeyInspectRequest{Input: string(pem.EncodeToMemory(&pem.Block{Type: kind, Bytes: data}))})
		if e != nil || kind == "EC PRIVATE KEY" && !strings.HasPrefix(d["authorized_keys"].(string), "ecdsa-sha2-nistp384 ") {
			t.Fatal(d, e)
		}
	}
	p224, err := ecdsa.GenerateKey(elliptic.P224(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	der, err := x509.MarshalPKIXPublicKey(&p224.PublicKey)
	if err != nil {
		t.Fatal(err)
	}
	info, err := KeyInspect(KeyInspectRequest{Input: string(pem.EncodeToMemory(&pem.Block{Type: "PUBLIC KEY", Bytes: der}))})
	if err != nil || info["curve"] != "P-224" || info["authorized_keys"] != nil {
		t.Fatal(info, err)
	}
	if _, e := KeyInspect(KeyInspectRequest{}); e == nil {
		t.Fatal("empty key")
	}
}
