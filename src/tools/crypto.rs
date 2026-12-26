use super::*;
use ed25519_dalek::{SigningKey, VerifyingKey};
use rsa::{
    pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey},
    pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey},
    RsaPrivateKey, RsaPublicKey,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use x509_parser::{
    prelude::{
        FromDer, GeneralName, ParsedExtension, SubjectPublicKeyInfo, X509Certificate,
        X509CertificationRequest, X509Name,
    },
    public_key::PublicKey,
};

pub(super) fn run(path: &str, q: &Query) -> Result<Value> {
    match path {
        "security/keygen" => keygen(q),
        "security/hmac" => mac(q),
        "security/key-inspect" => inspect(q),
        "security/certgen" => certgen(q),
        _ => decode(q.s("input")),
    }
}
fn mac(q: &Query) -> Result<Value> {
    use ring::hmac::*;
    let digest = match q.s("algorithm").to_ascii_lowercase().as_str() {
        "" | "sha256" => HMAC_SHA256,
        "sha512" => HMAC_SHA512,
        "sha1" => HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        _ => bail!("unsupported digest"),
    };
    let key = Key::new(digest, q.s("key").as_bytes());
    let msg = q.s("message").as_bytes();
    let tag = sign(&key, msg);
    let bytes = tag.as_ref();
    let mut out = json!({"hex":HEXLOWER.encode(bytes),"base64":BASE64.encode(bytes)});
    if !q.s("expected").is_empty() {
        let s = q.s("expected").trim();
        let expected = HEXLOWER_PERMISSIVE
            .decode(s.as_bytes())
            .ok()
            .filter(|b| b.len() == bytes.len())
            .or_else(|| unbase64(s).ok());
        out["verified"] = json!(expected.is_some_and(|b| verify(&key, msg, &b).is_ok()))
    }
    Ok(out)
}
fn pem_text(kind: &str, b: &[u8]) -> String {
    pem::encode_config(
        &pem::Pem::new(kind, b),
        pem::EncodeConfig::new().set_line_ending(pem::LineEnding::LF),
    )
}
fn blocks(mut s: &str) -> Result<Vec<pem::Pem>> {
    let err = "expected PEM certificates or certificate requests";
    ensure!(s.len() <= 512 << 10, "PEM input exceeds 512 KiB");
    let mut list = vec![];
    s = s.trim();
    while !s.is_empty() {
        ensure!(list.len() < 256, "PEM input exceeds 256 blocks");
        let tag = s
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("-----BEGIN "))
            .and_then(|l| l.strip_suffix("-----"))
            .ok_or_else(|| anyhow!(err))?;
        ensure!(
            !tag.is_empty() && tag.len() <= 64 && tag.is_ascii(),
            "{err}"
        );
        let end = format!("-----END {tag}-----");
        let end_start = s.find(&end).ok_or_else(|| anyhow!(err))?;
        ensure!(s[..end_start].ends_with('\n'), "{err}");
        let i = end_start + end.len();
        ensure!(
            !s[11..i].contains("-----BEGIN ")
                && s[i..]
                    .split('\n')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .is_empty(),
            "{err}"
        );
        list.push(pem::parse(&s[..i]).map_err(|_| anyhow!(err))?);
        s = s[i..].trim()
    }
    ensure!(!list.is_empty(), "{err}");
    Ok(list)
}
fn single(s: &str, err: &'static str) -> Result<pem::Pem> {
    let mut list = blocks(s).map_err(|_| anyhow!(err))?;
    ensure!(list.len() == 1, "{err}");
    Ok(list.remove(0))
}
fn fingerprint(b: &[u8]) -> String {
    format!("SHA256:{}", BASE64_NOPAD.encode(&Sha256::digest(b)))
}
fn generate(alg: &str) -> Result<Vec<u8>> {
    let mut rng = rand::rngs::OsRng;
    let der = match alg {
        "" | "ed25519" => ed25519_dalek::pkcs8::KeypairBytes {
            secret_key: SigningKey::generate(&mut rng).to_bytes(),
            public_key: None,
        }
        .to_pkcs8_der()?,
        "ecdsa" | "p256" | "ecdsa-p256" => p256::SecretKey::random(&mut rng).to_pkcs8_der()?,
        "rsa" | "rsa-2048" => RsaPrivateKey::new(&mut rng, 2048)?.to_pkcs8_der()?,
        _ => bail!("unsupported key algorithm"),
    };
    Ok(der.as_bytes().to_vec())
}
fn public(tag: &str, b: &[u8]) -> Result<Vec<u8>> {
    let der = match tag {
        "RSA PRIVATE KEY" => RsaPrivateKey::from_pkcs1_der(b)?
            .to_public_key()
            .to_public_key_der()?,
        "RSA PUBLIC KEY" => RsaPublicKey::from_pkcs1_der(b)?.to_public_key_der()?,
        "PRIVATE KEY" | "PUBLIC KEY" | "EC PRIVATE KEY" => {
            if tag == "PRIVATE KEY" {
                if let Ok(key) = SigningKey::from_pkcs8_der(b) {
                    return Ok(key.verifying_key().to_public_key_der()?.to_vec());
                }
                if let Ok(key) = RsaPrivateKey::from_pkcs8_der(b) {
                    return Ok(key.to_public_key().to_public_key_der()?.to_vec());
                }
            }
            if tag == "PUBLIC KEY" {
                if let Ok(key) = VerifyingKey::from_public_key_der(b) {
                    return Ok(key.to_public_key_der()?.to_vec());
                }
                if let Ok(key) = RsaPublicKey::from_public_key_der(b) {
                    return Ok(key.to_public_key_der()?.to_vec());
                }
            }
            macro_rules! curve {
                ($p:ident) => {
                    if let Ok(key) = match tag {
                        "PUBLIC KEY" => $p::PublicKey::from_public_key_der(b).map_err(|_| ()),
                        "EC PRIVATE KEY" => $p::SecretKey::from_sec1_der(b)
                            .map(|k| k.public_key())
                            .map_err(|_| ()),
                        _ => $p::SecretKey::from_pkcs8_der(b)
                            .map(|k| k.public_key())
                            .map_err(|_| ()),
                    } {
                        return Ok(key.to_public_key_der()?.to_vec());
                    }
                };
            }
            curve!(p224);
            curve!(p256);
            curve!(p384);
            curve!(p521);
            bail!("unsupported key")
        }
        _ => bail!("unsupported key"),
    };
    Ok(der.to_vec())
}
fn info(spki: &SubjectPublicKeyInfo) -> (&'static str, usize) {
    let bits = spki.parsed().map_or(0, |k| k.key_size());
    match spki.algorithm.algorithm.to_id_string().as_str() {
        "1.2.840.113549.1.1.1" => ("RSA", bits),
        "1.2.840.10045.2.1" => ("ECDSA", if bits == 528 { 521 } else { bits }),
        "1.3.101.112" => ("Ed25519", 256),
        "1.2.840.10040.4.1" => ("DSA", bits),
        _ => ("0", 0),
    }
}
fn ssh(der: &[u8]) -> Result<(String, String)> {
    let (_, spki) =
        SubjectPublicKeyInfo::from_der(der).map_err(|_| anyhow!("invalid public key"))?;
    let (alg, bits) = info(&spki);
    let mut wire = vec![];
    let mut field = |b: &[u8]| {
        wire.extend((b.len() as u32).to_be_bytes());
        wire.extend(b)
    };
    let name = match alg {
        "Ed25519" => "ssh-ed25519".into(),
        "ECDSA" => format!("ecdsa-sha2-nistp{bits}"),
        _ => "ssh-rsa".into(),
    };
    field(name.as_bytes());
    if let PublicKey::RSA(k) = spki.parsed()? {
        field(k.exponent);
        field(k.modulus)
    } else {
        if alg == "ECDSA" {
            field(format!("nistp{bits}").as_bytes())
        }
        field(&spki.subject_public_key.data)
    }
    Ok((
        format!("{name} {}", BASE64.encode(&wire)),
        fingerprint(&wire),
    ))
}
fn keygen(q: &Query) -> Result<Value> {
    let key = generate(&q.s("algorithm").to_ascii_lowercase())?;
    let der = public("PRIVATE KEY", &key)?;
    let (ssh, fp) = ssh(&der)?;
    let (_, spki) =
        SubjectPublicKeyInfo::from_der(&der).map_err(|_| anyhow!("invalid public key"))?;
    let (algorithm, bits) = info(&spki);
    Ok(
        json!({"algorithm":algorithm,"bits":bits,"private_pem":pem_text("PRIVATE KEY",&key),"public_pem":pem_text("PUBLIC KEY",&der),"authorized_keys":ssh,"fingerprint":fp}),
    )
}
fn cert(b: &[u8]) -> Result<X509Certificate<'_>> {
    let (rest, c) = X509Certificate::from_der(b).map_err(|_| anyhow!("invalid certificate"))?;
    ensure!(rest.is_empty(), "invalid certificate");
    Ok(c)
}
fn csr(b: &[u8]) -> Result<X509CertificationRequest<'_>> {
    let (rest, c) = X509CertificationRequest::from_der(b)
        .map_err(|_| anyhow!("invalid certificate request"))?;
    ensure!(rest.is_empty(), "invalid certificate request");
    Ok(c)
}
fn inspect(q: &Query) -> Result<Value> {
    let bad = "expected one unencrypted RSA, ECDSA or Ed25519 PEM key";
    let block = single(q.s("input"), bad)?;
    let tag = block.tag();
    ensure!(block.contents().len() <= 16 << 10, "key exceeds 16 KiB");
    let der = public(tag, block.contents()).map_err(|_| anyhow!(bad))?;
    let (_, spki) = SubjectPublicKeyInfo::from_der(&der).map_err(|_| anyhow!(bad))?;
    let (alg, bits) = info(&spki);
    let mut out = json!({"kind":if tag.contains("PRIVATE"){"private"}else{"public"},"format":tag,"algorithm":alg,"bits":bits,"fingerprint":fingerprint(&der),"public_pem":pem_text("PUBLIC KEY",&der)});
    if alg == "ECDSA" {
        out["curve"] = json!(format!("P-{bits}"))
    }
    if bits == 224 && alg == "ECDSA" {
        out["warnings"] = json!(["OpenSSH does not support P-224. Use the PKIX public key."])
    } else {
        out["authorized_keys"] = json!(ssh(&der)?.0)
    }
    if !q.s("other").trim().is_empty() {
        let err = "expected one PEM certificate or signed CSR";
        let b = single(q.s("other"), err)?;
        let other = match b.tag() {
            "CERTIFICATE" => cert(b.contents())
                .map_err(|_| anyhow!(err))?
                .public_key()
                .raw
                .to_vec(),
            "CERTIFICATE REQUEST" | "NEW CERTIFICATE REQUEST" => {
                let c = csr(b.contents()).map_err(|_| anyhow!(err))?;
                c.verify_signature().map_err(|_| anyhow!(err))?;
                c.certification_request_info.subject_pki.raw.to_vec()
            }
            _ => bail!(err),
        };
        out["match"] = json!(der == other);
        out["other_fingerprint"] = json!(fingerprint(&other))
    }
    Ok(out)
}
fn certgen(q: &Query) -> Result<Value> {
    use rcgen::{
        CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
        KeyUsagePurpose, SerialNumber,
    };
    let days = match q.0.get("validity_days") {
        None => 365,
        Some(v) => v
            .as_i64()
            .ok_or_else(|| anyhow!("expected validity of 1–825 days"))?,
    };
    let cn = q.s("common_name").trim();
    ensure!(
        !cn.is_empty()
            && !cn.chars().chain(q.s("org").chars()).any(char::is_control)
            && (1..=825).contains(&days),
        "provide a common name and validity of 1–825 days"
    );
    let names = if q.s("sans").trim().is_empty() {
        cn
    } else {
        q.s("sans")
    };
    let mut sans = vec![];
    for s in names.split(',').map(str::trim) {
        ensure!(sans.len() < 256, "use up to 256 alternative names");
        if s.parse::<std::net::IpAddr>().is_err() {
            ensure!(s.len() <= 253, "DNS name too long");
            ensure!(
                !(s.contains('.') && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                    && s.strip_prefix("*.")
                        .unwrap_or(s)
                        .split('.')
                        .all(|v| !v.is_empty()
                            && v.len() <= 63
                            && !v.starts_with('-')
                            && !v.ends_with('-')
                            && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')),
                "invalid DNS name or IP"
            )
        }
        sans.push(s.to_string())
    }
    let alg = q.s("key_type");
    ensure!(
        matches!(alg, "" | "ed25519" | "ecdsa-p256"),
        "unsupported key type"
    );
    let key = generate(alg)?;
    let pair = KeyPair::try_from(key.as_slice())?;
    let mut p = CertificateParams::new(sans)?;
    p.distinguished_name = DistinguishedName::new();
    if !q.s("org").is_empty() {
        p.distinguished_name
            .push(DnType::OrganizationName, q.s("org"))
    }
    p.distinguished_name.push(DnType::CommonName, cn);
    let (kind, der) = match q.s("mode") {
        "csr" => (
            "CERTIFICATE REQUEST",
            p.serialize_request(&pair)?.der().to_vec(),
        ),
        "" | "selfsigned" => {
            let mut serial = [0u8; 16];
            getrandom::fill(&mut serial).map_err(|_| anyhow!("random source unavailable"))?;
            p.serial_number = Some(SerialNumber::from_slice(&serial));
            p.not_before = OffsetDateTime::now_utc();
            p.not_after = p.not_before + time::Duration::days(days);
            p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
            p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
            p.is_ca = IsCa::ExplicitNoCa;
            ("CERTIFICATE", p.self_signed(&pair)?.der().to_vec())
        }
        _ => bail!("unsupported mode"),
    };
    Ok(
        json!({"output":pem_text(kind,&der),"private_key":pem_text("PRIVATE KEY",&key),"sha256":HEXUPPER.encode(&Sha256::digest(&der))}),
    )
}
fn name(dn: &X509Name) -> String {
    let mut names = vec![];
    for a in dn.iter_attributes() {
        let id = a.attr_type().to_id_string();
        let k = match id.as_str() {
            "2.5.4.3" => "CN",
            "2.5.4.6" => "C",
            "2.5.4.7" => "L",
            "2.5.4.8" => "ST",
            "2.5.4.9" => "STREET",
            "2.5.4.10" => "O",
            "2.5.4.11" => "OU",
            "2.5.4.17" => "POSTALCODE",
            "2.5.4.5" => "SERIALNUMBER",
            _ => &id,
        };
        let mut v = String::new();
        let s = a.as_str().unwrap_or_default();
        for (i, c) in s.char_indices() {
            if ",+\"\\<>;".contains(c)
                || i == 0 && c == '#'
                || c == ' ' && (i == 0 || i + 1 == s.len())
            {
                v.push('\\')
            }
            v.push(c)
        }
        names.push(format!("{k}={v}"))
    }
    names.reverse();
    names.join(",")
}
fn signature(oid: &str) -> &'static str {
    match oid {
        "1.3.101.112" => "Ed25519",
        "1.2.840.10045.4.1" => "ECDSA-SHA1",
        "1.2.840.10045.4.3.2" => "ECDSA-SHA256",
        "1.2.840.10045.4.3.3" => "ECDSA-SHA384",
        "1.2.840.10045.4.3.4" => "ECDSA-SHA512",
        "1.2.840.113549.1.1.4" => "MD5-RSA",
        "1.2.840.113549.1.1.5" => "SHA1-RSA",
        "1.2.840.113549.1.1.11" => "SHA256-RSA",
        "1.2.840.113549.1.1.12" => "SHA384-RSA",
        "1.2.840.113549.1.1.13" => "SHA512-RSA",
        "1.2.840.10040.4.3" => "DSA-SHA1",
        _ => "0",
    }
}
fn extensions<'a, 'b: 'a>(m: &mut Value, exts: impl Iterator<Item = &'a ParsedExtension<'b>>) {
    let (mut dns, mut ip, mut email, mut uri) = (vec![], vec![], vec![], vec![]);
    let mut ca = false;
    let mut ku = vec![];
    let mut eku = Vec::<String>::new();
    for ext in exts {
        match ext {
            ParsedExtension::SubjectAlternativeName(san) => {
                for n in &san.general_names {
                    match n {
                        GeneralName::DNSName(v) => dns.push(*v),
                        GeneralName::RFC822Name(v) => email.push(*v),
                        GeneralName::URI(v) => uri.push(*v),
                        GeneralName::IPAddress(b) => {
                            if let Ok(v) = <[u8; 4]>::try_from(*b) {
                                ip.push(std::net::Ipv4Addr::from(v).to_string())
                            } else if let Ok(v) = <[u8; 16]>::try_from(*b) {
                                ip.push(std::net::Ipv6Addr::from(v).to_canonical().to_string())
                            }
                        }
                        _ => (),
                    }
                }
            }
            ParsedExtension::BasicConstraints(b) => ca = b.ca,
            ParsedExtension::KeyUsage(k) => {
                for (i, s) in [
                    "Digital Signature",
                    "Content Commitment",
                    "Key Encipherment",
                    "Data Encipherment",
                    "Key Agreement",
                    "Certificate Signing",
                    "CRL Signing",
                    "Encipher Only",
                    "Decipher Only",
                ]
                .iter()
                .enumerate()
                {
                    if k.flags & (1 << i) != 0 {
                        ku.push(*s)
                    }
                }
            }
            ParsedExtension::ExtendedKeyUsage(e) => {
                for (on, s) in [
                    (e.any, "Any"),
                    (e.server_auth, "Server Auth"),
                    (e.client_auth, "Client Auth"),
                    (e.code_signing, "Code Signing"),
                    (e.email_protection, "Email Protection"),
                    (e.time_stamping, "Time Stamping"),
                    (e.ocsp_signing, "OCSP Signing"),
                ] {
                    if on {
                        eku.push(s.into())
                    }
                }
                for oid in &e.other {
                    let v = oid.to_id_string();
                    eku.push(match v.as_str() {
                        "1.3.6.1.5.5.7.3.5" => "IPSEC End System".into(),
                        "1.3.6.1.5.5.7.3.6" => "IPSEC Tunnel".into(),
                        "1.3.6.1.5.5.7.3.7" => "IPSEC User".into(),
                        _ => v,
                    })
                }
            }
            _ => (),
        }
    }
    m["dns"] = json!((!dns.is_empty()).then_some(dns));
    m["ip"] = json!((!ip.is_empty()).then_some(ip));
    m["email"] = json!((!email.is_empty()).then_some(email));
    m["uri"] = json!(uri);
    m["is_ca"] = json!(ca);
    m["key_usage"] = json!(ku);
    m["ext_key_usage"] = json!(eku)
}
fn certificate(b: &[u8], tls: bool) -> Result<Value> {
    let c = cert(b)?;
    let after = c.validity().not_after.to_datetime();
    let left = (after - OffsetDateTime::now_utc()).as_seconds_f64() / 86400.;
    let mut m = json!({"subject":name(c.subject()),"issuer":name(c.issuer()),"sha256":HEXUPPER.encode(&Sha256::digest(b))});
    extensions(&mut m, c.extensions().iter().map(|e| e.parsed_extension()));
    if tls {
        let sans = ["dns", "ip", "email", "uri"]
            .iter()
            .flat_map(|k| m[k].as_array().into_iter().flatten())
            .collect::<Vec<_>>();
        return Ok(
            json!({"subject":m["subject"],"issuer":m["issuer"],"sha256":m["sha256"],"sans":sans,"expiry":after.format(&Rfc3339)?,"days_remaining":left.floor() as i64,"expired":left<0.,"not_yet_valid":c.validity().not_before.to_datetime()>OffsetDateTime::now_utc()}),
        );
    }
    let (alg, bits) = info(c.public_key());
    m["key_algorithm"] = json!(alg);
    m["key_bits"] = json!(bits);
    m["signature_algorithm"] = json!(signature(&c.signature_algorithm.algorithm.to_id_string()));
    m["serial_hex"] = json!(c.serial.to_str_radix(16).to_ascii_uppercase());
    m["not_before"] = json!(c.validity().not_before.to_datetime().format(&Rfc3339)?);
    m["not_after"] = json!(after.format(&Rfc3339)?);
    m["expired"] = json!(left < 0.);
    m["not_yet_valid"] = json!(c.validity().not_before.to_datetime() > OffsetDateTime::now_utc());
    m["days_remaining"] = json!(left.floor() as i64);
    Ok(m)
}
pub(super) fn peer(b: &[u8]) -> Result<Value> {
    certificate(b, true)
}
fn decode(s: &str) -> Result<Value> {
    let mut list = vec![];
    for block in blocks(s)? {
        let b = block.contents();
        let mut m = match block.tag() {
            "CERTIFICATE" => certificate(b, false)?,
            "CERTIFICATE REQUEST" => {
                let req = csr(b)?;
                let cri = &req.certification_request_info;
                let (alg, bits) = info(&cri.subject_pki);
                let mut m = json!({"subject":name(&cri.subject),"key_algorithm":alg,"key_bits":bits,"signature_algorithm":signature(&req.signature_algorithm.algorithm.to_id_string())});
                extensions(&mut m, req.requested_extensions().into_iter().flatten());
                m
            }
            _ => bail!("expected PEM certificates or certificate requests"),
        };
        m["type"] = json!(block.tag());
        m["sha1"] = json!(HEXUPPER.encode(&sha1::Sha1::digest(b)));
        m["sha256"] = json!(HEXUPPER.encode(&Sha256::digest(b)));
        list.push(m)
    }
    Ok(json!({"blocks":list}))
}
#[test]
fn generation_and_inspection() -> Result<()> {
    for key in ["ed25519", "ecdsa-p256"] {
        for mode in ["selfsigned", "csr"] {
            let v = certgen(&Query(
                json!({"common_name":"localhost","key_type":key,"mode":mode,"sans":"localhost, ::1, 127.0.0.1","org":"Dev"}),
            ))?;
            let text = v["output"].as_str().expect("expected string");
            let d = decode(&text.repeat(2))?;
            let b = &d["blocks"][0];
            assert_eq!(b["sha256"], v["sha256"]);
            assert_eq!(b["subject"], "CN=localhost,O=Dev");
            assert_eq!(b["key_bits"], 256);
            assert_eq!(b["ip"], json!(["::1", "127.0.0.1"]));
            assert_eq!(b["expired"].is_null(), mode == "csr");
            assert!(decode(&format!("{text}junk")).is_err());
            let p = inspect(&Query(json!({"input":v["private_key"],"other":text})))?;
            assert_eq!(p["match"], true);
            assert_eq!(
                inspect(&Query(json!({"input":p["public_pem"]})))?["fingerprint"],
                p["fingerprint"]
            );
        }
    }
    for n in [0, 826, -1] {
        assert!(certgen(&Query(json!({"common_name":"localhost","validity_days":n}))).is_err())
    }
    Ok(())
}
#[test]
fn keys_and_mac() -> Result<()> {
    for (alg, prefix) in [
        ("", "ssh-ed25519"),
        ("ecdsa", "ecdsa-sha2-nistp256"),
        ("rsa", "ssh-rsa"),
    ] {
        let v = keygen(&Query(json!({"algorithm":alg})))?;
        let (k, b) = v["authorized_keys"]
            .as_str()
            .expect("expected string")
            .split_once(' ')
            .expect("keys and mac fixture");
        assert_eq!(k, prefix);
        assert_eq!(fingerprint(&unbase64(b)?), v["fingerprint"]);
        assert_eq!(
            inspect(&Query(json!({"input":v["private_pem"]})))?["public_pem"],
            v["public_pem"]
        );
    }
    for alg in ["sha1", "sha256", "sha512"] {
        let mut q = Query(
            json!({"algorithm":alg,"key":"key","message":"The quick brown fox jumps over the lazy dog"}),
        );
        let m = mac(&q)?;
        if alg == "sha256" {
            assert_eq!(
                m["hex"],
                "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
            )
        }
        for k in ["hex", "base64"] {
            q.0["expected"] = m[k].clone();
            assert_eq!(mac(&q)?["verified"], true)
        }
        q.0["message"] = json!("changed");
        assert_eq!(mac(&q)?["verified"], false)
    }
    Ok(())
}
