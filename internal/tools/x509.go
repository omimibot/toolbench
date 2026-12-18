package tools

import (
	"bytes"
	"crypto/dsa"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/rsa"
	"crypto/sha1"
	"crypto/sha256"
	"crypto/x509"
	"encoding/asn1"
	"encoding/pem"
	"errors"
	"fmt"
	"math"
	"strings"
	"time"
)

type Source struct{ Input string }

func DecodeX509(q Source) (M, error) {
	rest := []byte(strings.TrimSpace(q.Input))
	list := []M{}
	now := time.Now()
	bad := errors.New("expected PEM certificates or certificate requests")
	for len(rest) > 0 {
		b, r := pem.Decode(rest)
		if b == nil || !bytes.HasPrefix(rest, []byte("-----BEGIN ")) || bytes.Count(rest[:len(rest)-len(r)], []byte("-----BEGIN ")) != 1 {
			return nil, bad
		}
		rest = bytes.TrimSpace(r)
		m := M{"type": b.Type, "sha1": fmt.Sprintf("%X", sha1.Sum(b.Bytes)), "sha256": fmt.Sprintf("%X", sha256.Sum256(b.Bytes))}
		var c *x509.Certificate
		switch b.Type {
		case "CERTIFICATE":
			var err error
			c, err = x509.ParseCertificate(b.Bytes)
			if err != nil {
				return nil, err
			}
			m["issuer"] = c.Issuer.String()
			m["serial_hex"] = strings.ToUpper(c.SerialNumber.Text(16))
			m["not_before"] = c.NotBefore
			m["not_after"] = c.NotAfter
			m["expired"] = now.After(c.NotAfter)
			m["days_remaining"] = math.Floor(c.NotAfter.Sub(now).Hours() / 24)
		case "CERTIFICATE REQUEST":
			a, err := x509.ParseCertificateRequest(b.Bytes)
			if err != nil {
				return nil, err
			}
			c = &x509.Certificate{Subject: a.Subject, PublicKey: a.PublicKey, PublicKeyAlgorithm: a.PublicKeyAlgorithm, SignatureAlgorithm: a.SignatureAlgorithm, DNSNames: a.DNSNames, IPAddresses: a.IPAddresses, EmailAddresses: a.EmailAddresses, URIs: a.URIs}
			for _, ext := range a.Extensions {
				switch ext.Id.String() {
				case "2.5.29.15":
					var flags asn1.BitString
					if _, err := asn1.Unmarshal(ext.Value, &flags); err != nil {
						return nil, err
					}
					for i := 0; i < 9; i++ {
						if flags.At(i) != 0 {
							c.KeyUsage |= 1 << i
						}
					}
				case "2.5.29.37":
					var usages []asn1.ObjectIdentifier
					if _, err := asn1.Unmarshal(ext.Value, &usages); err != nil {
						return nil, err
					}
					for _, oid := range usages {
						if len(oid) == 9 && oid[:8].String() == "1.3.6.1.5.5.7.3" && oid[8] >= 1 && oid[8] <= 9 {
							c.ExtKeyUsage = append(c.ExtKeyUsage, x509.ExtKeyUsage(oid[8]))
						} else {
							c.UnknownExtKeyUsage = append(c.UnknownExtKeyUsage, oid)
						}
					}
				case "2.5.29.19":
					var constraints struct {
						CA      bool `asn1:"optional"`
						PathLen int  `asn1:"optional"`
					}
					if _, err := asn1.Unmarshal(ext.Value, &constraints); err != nil {
						return nil, err
					}
					c.IsCA = constraints.CA
				}
			}
		default:
			return nil, bad
		}
		bits := 0
		switch k := c.PublicKey.(type) {
		case *rsa.PublicKey:
			bits = k.N.BitLen()
		case *ecdsa.PublicKey:
			bits = k.Curve.Params().BitSize
		case ed25519.PublicKey:
			bits = len(k) * 8
		case *dsa.PublicKey:
			bits = k.P.BitLen()
		}
		m["subject"] = c.Subject.String()
		m["key_algorithm"] = c.PublicKeyAlgorithm.String()
		m["key_bits"] = bits
		m["signature_algorithm"] = c.SignatureAlgorithm.String()
		m["dns"] = c.DNSNames
		m["ip"] = c.IPAddresses
		m["email"] = c.EmailAddresses
		uris := []string{}
		for _, u := range c.URIs {
			uris = append(uris, u.String())
		}
		m["uri"] = uris
		m["is_ca"] = c.IsCA
		ku, eku := []string{}, []string{}
		for i, s := range []string{"Digital Signature", "Content Commitment", "Key Encipherment", "Data Encipherment", "Key Agreement", "Certificate Signing", "CRL Signing", "Encipher Only", "Decipher Only"} {
			if c.KeyUsage&(1<<i) != 0 {
				ku = append(ku, s)
			}
		}
		names := []string{"Any", "Server Auth", "Client Auth", "Code Signing", "Email Protection", "IPSEC End System", "IPSEC Tunnel", "IPSEC User", "Time Stamping", "OCSP Signing", "Microsoft Server Gated Crypto", "Netscape Server Gated Crypto", "Microsoft Commercial Code Signing", "Microsoft Kernel Code Signing"}
		for _, u := range c.ExtKeyUsage {
			if int(u) < len(names) {
				eku = append(eku, names[u])
			}
		}
		for _, u := range c.UnknownExtKeyUsage {
			eku = append(eku, u.String())
		}
		m["key_usage"] = ku
		m["ext_key_usage"] = eku
		list = append(list, m)
	}
	if len(list) == 0 {
		return nil, bad
	}
	return M{"blocks": list}, nil
}
