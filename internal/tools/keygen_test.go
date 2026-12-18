package tools

import (
	"bytes"
	"crypto"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/binary"
	"encoding/pem"
	"strings"
	"testing"
)

func TestKeygen(t *testing.T) {
	for alg, name := range map[string]string{"": "ssh-ed25519", "ecdsa": "ecdsa-sha2-nistp256", "rsa": "ssh-rsa"} {
		m, e := Keygen(KeyRequest{alg})
		if e != nil {
			t.Fatal(e)
		}
		priv, _ := pem.Decode([]byte(m["private_pem"].(string)))
		pub, _ := pem.Decode([]byte(m["public_pem"].(string)))
		key, e := x509.ParsePKCS8PrivateKey(priv.Bytes)
		if e != nil {
			t.Fatal(e)
		}
		der, e := x509.MarshalPKIXPublicKey(key.(crypto.Signer).Public())
		if e != nil || !bytes.Equal(der, pub.Bytes) {
			t.Fatal("public key mismatch")
		}
		parts := strings.Fields(m["authorized_keys"].(string))
		wire, e := base64.StdEncoding.DecodeString(parts[1])
		sum := sha256.Sum256(wire)
		if e != nil || parts[0] != name || m["fingerprint"] != "SHA256:"+base64.RawStdEncoding.EncodeToString(sum[:]) {
			t.Fatal(alg)
		}
		var fields [][]byte
		for len(wire) > 0 {
			n := binary.BigEndian.Uint32(wire)
			fields = append(fields, wire[4:4+n])
			wire = wire[4+n:]
		}
		if string(fields[0]) != name {
			t.Fatal(alg)
		}
		switch alg {
		case "":
			if len(fields[1]) != 32 {
				t.Fatal(alg)
			}
		case "ecdsa":
			if string(fields[1]) != "nistp256" || len(fields[2]) != 65 {
				t.Fatal(alg)
			}
		case "rsa":
			if !bytes.Equal(fields[1], []byte{1, 0, 1}) || len(fields[2]) != 257 || fields[2][0] != 0 {
				t.Fatal(alg)
			}
		}
	}
}

func TestHMAC(t *testing.T) {
	for _, alg := range []string{"sha256", "sha512", "sha1"} {
		q := MACRequest{Algorithm: alg, Key: "key", Message: "The quick brown fox jumps over the lazy dog"}
		m, e := HMAC(q)
		if e != nil {
			t.Fatal(e)
		}
		if alg == "sha256" && m["hex"] != "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8" {
			t.Fatal(m)
		}
		for _, k := range []string{"hex", "base64"} {
			q.Expected = m[k].(string)
			got, e := HMAC(q)
			if e != nil || got["verified"] != true {
				t.Fatal(got, e)
			}
		}
		q.Message += "."
		got, e := HMAC(q)
		if e != nil || got["verified"] != false {
			t.Fatal(got, e)
		}
	}
}
