package tools

import (
	"bytes"
	"crypto"
	"crypto/x509"
	"encoding/pem"
	"testing"
	"time"
)

func TestCertGen(t *testing.T) {
	for _, kind := range []string{"ed25519", "ecdsa-p256"} {
		for _, mode := range []string{"selfsigned", "csr"} {
			m, e := CertGen(CertRequest{CommonName: "localhost", SANs: "localhost, ::1, 127.0.0.1", Mode: mode, KeyType: kind, Org: "Dev"})
			if e != nil {
				t.Fatal(e)
			}
			p := m["output"].(string)
			d, e := DecodeX509(Source{p})
			if e != nil || d["blocks"].([]M)[0]["sha256"] != m["sha256"] {
				t.Fatal(e)
			}
			priv, _ := pem.Decode([]byte(m["private_key"].(string)))
			key, e := x509.ParsePKCS8PrivateKey(priv.Bytes)
			if e != nil {
				t.Fatal(e)
			}
			pub, e := x509.MarshalPKIXPublicKey(key.(crypto.Signer).Public())
			if e != nil {
				t.Fatal(e)
			}
			block, _ := pem.Decode([]byte(p))
			if mode == "csr" {
				r, e := x509.ParseCertificateRequest(block.Bytes)
				if e != nil || r.CheckSignature() != nil || !bytes.Equal(pub, r.RawSubjectPublicKeyInfo) || len(r.IPAddresses) != 2 {
					t.Fatal("CSR", e)
				}
			} else {
				c, e := x509.ParseCertificate(block.Bytes)
				if e != nil || c.CheckSignature(c.SignatureAlgorithm, c.RawTBSCertificate, c.Signature) != nil || c.NotAfter.Sub(c.NotBefore) != 365*24*time.Hour || c.VerifyHostname("::1") != nil || c.VerifyHostname("localhost") != nil || !bytes.Equal(pub, c.RawSubjectPublicKeyInfo) {
					t.Fatal("certificate", e)
				}
			}
		}
	}
	for _, days := range []int{0, 826, -1} {
		if _, e := CertGen(CertRequest{CommonName: "localhost", ValidityDays: &days}); e == nil {
			t.Fatal(days)
		}
	}
}
