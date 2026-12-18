package tools

import (
	"crypto/ed25519"
	"crypto/rand"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"math/big"
	"net"
	"net/url"
	"testing"
	"time"
)

func TestPEMChain(t *testing.T) {
	pub, priv, e := ed25519.GenerateKey(rand.Reader)
	if e != nil {
		t.Fatal(e)
	}
	c := &x509.Certificate{Subject: pkix.Name{CommonName: "local"}, SerialNumber: big.NewInt(255), NotBefore: time.Now().Add(-time.Hour * 48), NotAfter: time.Now().Add(-time.Hour), DNSNames: []string{"local"}, EmailAddresses: []string{"a@local"}, IPAddresses: []net.IP{net.ParseIP("::1")}, URIs: []*url.URL{{Scheme: "https", Host: "local"}}, KeyUsage: x509.KeyUsageCertSign, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth}, BasicConstraintsValid: true, IsCA: true}
	der, e := x509.CreateCertificate(rand.Reader, c, c, pub, priv)
	if e != nil {
		t.Fatal(e)
	}
	req, e := x509.CreateCertificateRequest(rand.Reader, &x509.CertificateRequest{Subject: c.Subject, DNSNames: c.DNSNames}, priv)
	if e != nil {
		t.Fatal(e)
	}
	cert := string(pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: der}))
	csr := string(pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE REQUEST", Bytes: req}))
	d, e := DecodeX509(Source{cert + cert + csr})
	if e != nil {
		t.Fatal(e)
	}
	list := d["blocks"].([]M)
	m := list[0]
	if len(list) != 3 || m["serial_hex"] != "FF" || m["expired"] != true || m["is_ca"] != true || m["key_bits"] != 256 || m["uri"].([]string)[0] != "https://local" || len(m["sha256"].(string)) != 64 || list[2]["subject"] != "CN=local" || list[2]["expired"] != nil {
		t.Fatal(list)
	}
	for _, s := range []string{"", cert + "junk", "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"} {
		if _, e := DecodeX509(Source{s}); e == nil {
			t.Fatal("accepted invalid PEM")
		}
	}
}
