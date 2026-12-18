package tools

import (
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"fmt"
	"math/big"
	"net"
	"strings"
	"time"
)

type CertRequest struct {
	Mode, SANs, Org string
	KeyType         string `json:"key_type"`
	CommonName      string `json:"common_name"`
	ValidityDays    *int   `json:"validity_days"`
}

func CertGen(q CertRequest) (M, error) {
	days := 365
	if q.ValidityDays != nil {
		days = *q.ValidityDays
	}
	cn := strings.TrimSpace(q.CommonName)
	if cn == "" || days < 1 || days > 825 {
		return nil, fmt.Errorf("provide a common name and validity of 1–825 days")
	}
	req := &x509.CertificateRequest{Subject: pkix.Name{CommonName: cn}}
	if q.Org != "" {
		req.Subject.Organization = []string{q.Org}
	}
	names := q.SANs
	if strings.TrimSpace(names) == "" {
		names = cn
	}
	for _, s := range strings.Split(names, ",") {
		s = strings.TrimSpace(s)
		if ip := net.ParseIP(s); ip != nil {
			req.IPAddresses = append(req.IPAddresses, ip)
		} else {
			if len(s) > 253 {
				return nil, fmt.Errorf("DNS name too long")
			}
			for _, label := range strings.Split(strings.TrimPrefix(s, "*."), ".") {
				if len(label) == 0 || len(label) > 63 || label[0] == '-' || label[len(label)-1] == '-' || strings.Trim(label, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-") != "" {
					return nil, fmt.Errorf("invalid DNS name or IP")
				}
			}
			req.DNSNames = append(req.DNSNames, s)
		}
	}
	var key crypto.Signer
	var err error
	switch q.KeyType {
	case "ed25519", "":
		_, key, err = ed25519.GenerateKey(rand.Reader)
	case "ecdsa-p256":
		key, err = ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	default:
		return nil, fmt.Errorf("unsupported key type")
	}
	if err != nil {
		return nil, err
	}
	var der []byte
	kind := "CERTIFICATE"
	switch q.Mode {
	case "csr":
		kind += " REQUEST"
		der, err = x509.CreateCertificateRequest(rand.Reader, req, key)
	case "selfsigned", "":
		serial, e := rand.Int(rand.Reader, new(big.Int).Lsh(big.NewInt(1), 128))
		if e != nil {
			return nil, e
		}
		now := time.Now().UTC()
		c := &x509.Certificate{
			SerialNumber:          serial.Add(serial, big.NewInt(1)),
			Subject:               req.Subject,
			DNSNames:              req.DNSNames,
			IPAddresses:           req.IPAddresses,
			NotBefore:             now,
			NotAfter:              now.AddDate(0, 0, days),
			KeyUsage:              x509.KeyUsageDigitalSignature,
			ExtKeyUsage:           []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
			BasicConstraintsValid: true,
		}
		der, err = x509.CreateCertificate(rand.Reader, c, c, key.Public(), key)
	default:
		return nil, fmt.Errorf("unsupported mode")
	}
	if err != nil {
		return nil, err
	}
	priv, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		return nil, err
	}
	return M{
		"output":      string(pem.EncodeToMemory(&pem.Block{Type: kind, Bytes: der})),
		"private_key": string(pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: priv})),
		"sha256":      fmt.Sprintf("%X", sha256.Sum256(der)),
	}, nil
}
