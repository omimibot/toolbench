package tools

import (
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/hmac"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha1"
	"crypto/sha256"
	"crypto/sha512"
	"crypto/x509"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"encoding/pem"
	"errors"
	"hash"
	"math/big"
	"strconv"
	"strings"
)

type KeyRequest struct{ Algorithm string }

func Keygen(q KeyRequest) (M, error) {
	var key crypto.Signer
	var err error
	switch strings.ToLower(q.Algorithm) {
	case "", "ed25519":
		_, key, err = ed25519.GenerateKey(rand.Reader)
	case "ecdsa", "p256", "ecdsa-p256":
		key, err = ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	case "rsa", "rsa-2048":
		key, err = rsa.GenerateKey(rand.Reader, 2048)
	default:
		return nil, errors.New("unsupported key algorithm")
	}
	if err != nil {
		return nil, err
	}
	priv, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		return nil, err
	}
	pub, err := x509.MarshalPKIXPublicKey(key.Public())
	if err != nil {
		return nil, err
	}
	name, wire := sshPublic(key.Public())
	sum := sha256.Sum256(wire)
	return M{
		"private_pem":     string(pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: priv})),
		"public_pem":      string(pem.EncodeToMemory(&pem.Block{Type: "PUBLIC KEY", Bytes: pub})),
		"authorized_keys": name + " " + base64.StdEncoding.EncodeToString(wire),
		"fingerprint":     "SHA256:" + base64.RawStdEncoding.EncodeToString(sum[:]),
	}, nil
}

func sshPublic(pub crypto.PublicKey) (string, []byte) {
	var name string
	var fields [][]byte
	switch k := pub.(type) {
	case ed25519.PublicKey:
		name = "ssh-ed25519"
		fields = [][]byte{k}
	case *ecdsa.PublicKey:
		curve := "nistp" + strconv.Itoa(k.Params().BitSize)
		name = "ecdsa-sha2-" + curve
		fields = [][]byte{[]byte(curve), elliptic.Marshal(k.Curve, k.X, k.Y)}
	case *rsa.PublicKey:
		name = "ssh-rsa"
		mpint := func(n *big.Int) []byte {
			b := n.Bytes()
			if n.BitLen()%8 == 0 {
				return append([]byte{0}, b...)
			}
			return b
		}
		fields = [][]byte{mpint(big.NewInt(int64(k.E))), mpint(k.N)}
	}
	var wire []byte
	for _, f := range append([][]byte{[]byte(name)}, fields...) {
		wire = binary.BigEndian.AppendUint32(wire, uint32(len(f)))
		wire = append(wire, f...)
	}
	return name, wire
}

type MACRequest struct{ Algorithm, Key, Message, Expected string }

func HMAC(q MACRequest) (M, error) {
	var h func() hash.Hash
	switch strings.ToLower(q.Algorithm) {
	case "", "sha256":
		h = sha256.New
	case "sha512":
		h = sha512.New
	case "sha1":
		h = sha1.New
	default:
		return nil, errors.New("unsupported digest")
	}
	m := hmac.New(h, []byte(q.Key))
	m.Write([]byte(q.Message))
	sum := m.Sum(nil)
	out := M{"hex": hex.EncodeToString(sum), "base64": base64.StdEncoding.EncodeToString(sum)}
	if q.Expected != "" {
		s := strings.TrimSpace(q.Expected)
		b, e := hex.DecodeString(s)
		if e != nil || len(b) != len(sum) {
			b, e = base64.StdEncoding.DecodeString(s)
		}
		out["verified"] = e == nil && hmac.Equal(sum, b)
	}
	return out, nil
}
