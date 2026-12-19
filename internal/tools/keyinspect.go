package tools

import (
	"bytes"
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/pem"
	"errors"
	"strings"
)

type KeyInspectRequest struct{ Input, Other string }

func singlePEM(s string) *pem.Block {
	s = strings.TrimSpace(s)
	b, rest := pem.Decode([]byte(s))
	if !strings.HasPrefix(s, "-----BEGIN ") || strings.Count(s, "-----BEGIN ") != 1 || len(rest) > 0 {
		return nil
	}
	return b
}

func spkiFingerprint(der []byte) string {
	sum := sha256.Sum256(der)
	return "SHA256:" + base64.RawStdEncoding.EncodeToString(sum[:])
}

func KeyInspect(q KeyInspectRequest) (M, error) {
	b := singlePEM(q.Input)
	bad := errors.New("expected one unencrypted RSA, ECDSA or Ed25519 PEM key")
	if b == nil {
		return nil, bad
	}
	var key any
	var err error
	switch b.Type {
	case "RSA PRIVATE KEY":
		key, err = x509.ParsePKCS1PrivateKey(b.Bytes)
	case "RSA PUBLIC KEY":
		key, err = x509.ParsePKCS1PublicKey(b.Bytes)
	case "EC PRIVATE KEY":
		key, err = x509.ParseECPrivateKey(b.Bytes)
	case "PRIVATE KEY":
		key, err = x509.ParsePKCS8PrivateKey(b.Bytes)
	case "PUBLIC KEY":
		key, err = x509.ParsePKIXPublicKey(b.Bytes)
	default:
		return nil, bad
	}
	if err != nil {
		return nil, bad
	}
	out := M{"kind": "public", "format": b.Type}
	if signer, ok := key.(crypto.Signer); ok {
		key = signer.Public()
		out["kind"] = "private"
	}
	switch k := key.(type) {
	case *rsa.PublicKey:
		out["algorithm"] = "RSA"
		out["bits"] = k.N.BitLen()
	case *ecdsa.PublicKey:
		out["algorithm"] = "ECDSA"
		out["curve"] = k.Params().Name
		out["bits"] = k.Params().BitSize
	case ed25519.PublicKey:
		out["algorithm"] = "Ed25519"
		out["bits"] = len(k) * 8
	default:
		return nil, bad
	}
	der, err := x509.MarshalPKIXPublicKey(key)
	if err != nil {
		return nil, err
	}
	out["fingerprint"] = spkiFingerprint(der)
	out["public_pem"] = string(pem.EncodeToMemory(&pem.Block{Type: "PUBLIC KEY", Bytes: der}))
	if out["curve"] == "P-224" {
		out["warnings"] = []string{"OpenSSH does not support P-224. Use the PKIX public key."}
	} else {
		name, wire := sshPublic(key)
		out["authorized_keys"] = name + " " + base64.StdEncoding.EncodeToString(wire)
	}
	if strings.TrimSpace(q.Other) != "" {
		block := singlePEM(q.Other)
		bad := errors.New("expected one PEM certificate or signed CSR")
		if block == nil {
			return nil, bad
		}
		var pub any
		switch block.Type {
		case "CERTIFICATE":
			c, e := x509.ParseCertificate(block.Bytes)
			if e != nil {
				return nil, bad
			}
			pub = c.PublicKey
		case "CERTIFICATE REQUEST", "NEW CERTIFICATE REQUEST":
			c, e := x509.ParseCertificateRequest(block.Bytes)
			if e != nil || c.CheckSignature() != nil {
				return nil, bad
			}
			pub = c.PublicKey
		default:
			return nil, bad
		}
		other, e := x509.MarshalPKIXPublicKey(pub)
		if e != nil {
			return nil, bad
		}
		out["other_fingerprint"] = spkiFingerprint(other)
		out["match"] = bytes.Equal(der, other)
	}
	return out, nil
}
