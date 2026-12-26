use super::*;
use data_encoding::BASE64URL_NOPAD as URL;
use ring::hmac;

pub(super) fn hash(q: &Query) -> Result<Value> {
    let mut r = q.open()?;
    let mut buf = vec![0; 32768];
    let (mut md, mut sha, mut a, mut b, mut crc) = (
        md5::Md5::new(),
        sha1::Sha1::new(),
        Sha256::new(),
        sha2::Sha512::new(),
        crc32fast::Hasher::new(),
    );
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let s = &buf[..n];
        md.update(s);
        sha.update(s);
        a.update(s);
        b.update(s);
        crc.update(s)
    }
    let mut m = json!({
        "md5":format!("{:x}",md.finalize()),"sha1":format!("{:x}",sha.finalize()),"sha256":format!("{:x}",a.finalize()),"sha512":format!("{:x}",b.finalize()),"crc32":format!("{:08x}",crc.finalize())
    });
    let expected = q.s("expected");
    if !expected.is_empty() {
        m["match"] = json!(m
            .as_object()
            .expect("hash results are an object")
            .values()
            .filter_map(Value::as_str)
            .any(|v| v.eq_ignore_ascii_case(expected.trim())))
    }
    Ok(m)
}

pub(super) fn decode_url(s: &str) -> Result<Vec<u8>> {
    static DECODER: std::sync::LazyLock<data_encoding::Encoding> = std::sync::LazyLock::new(|| {
        let mut spec = URL.specification();
        spec.check_trailing_bits = false;
        spec.ignore = "\r\n".into();
        spec.encoding().expect("valid base64url alphabet")
    });
    DECODER
        .decode(s.as_bytes())
        .map_err(|e| anyhow!("illegal base64 data at input byte {}", e.position))
}

fn jwt_key(alg: &str, key: &str) -> Result<hmac::Key> {
    let bad = "expected HS256, HS384 or HS512 and a nonempty secret";
    ensure!(!key.is_empty(), bad);
    let alg = match alg {
        "HS256" => hmac::HMAC_SHA256,
        "HS384" => hmac::HMAC_SHA384,
        "HS512" => hmac::HMAC_SHA512,
        _ => bail!(bad),
    };
    Ok(hmac::Key::new(alg, key.as_bytes()))
}

pub(super) fn jwt(q: &Query) -> Result<Value> {
    let (secret, input) = (q.s("secret"), q.s("input"));
    if q.s("mode") == "sign" {
        let alg = q.s("algorithm");
        let raw = q.s("payload");
        let payload = if raw.is_empty() {
            input.to_owned()
        } else if raw.starts_with('"') {
            serde_json::from_str(raw)?
        } else {
            raw.to_owned()
        };
        ensure!(
            serde_json::from_str::<BTreeMap<String, &serde_json::value::RawValue>>(&payload)
                .is_ok(),
            "expected a JSON object payload"
        );
        let header = json!({"alg":alg,"typ":"JWT"}).to_string();
        let body = format!(
            "{}.{}",
            URL.encode(header.as_bytes()),
            URL.encode(payload.as_bytes())
        );
        let sig = URL.encode(hmac::sign(&jwt_key(alg, secret)?, body.as_bytes()).as_ref());
        return Ok(json!({"token":format!("{body}.{sig}"),"algorithm":alg}));
    }
    let mut parts = input.trim().split('.');
    let (Some(head), Some(body), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        bail!("expected three JWT segments")
    };
    let mut m = json!({"expiry":"unspecified","signature":"unverified"});
    for (k, s) in [("header", head), ("payload", body)] {
        let bytes = URL
            .decode(s.as_bytes())
            .map_err(|_| anyhow!("invalid JWT {k} base64url"))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| anyhow!("JWT {k} is not UTF-8"))?;
        m[k] = serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| anyhow!("invalid JWT {k} JSON object"))?;
    }
    let signature = URL
        .decode(sig.as_bytes())
        .map_err(|_| anyhow!("invalid JWT signature base64url"))?;
    let mut warnings = vec![];
    let alg = m["header"]["alg"].as_str().unwrap_or_default();
    if alg.eq_ignore_ascii_case("none") {
        warnings
            .push("alg: none disables signature protection. Do not trust these claims.".to_owned());
    } else if alg.is_empty() {
        warnings.push("Missing or invalid JWT algorithm.".to_owned());
    }
    if signature.is_empty() {
        warnings.push("Missing JWT signature. Claims are unauthenticated.".to_owned());
    }
    if !secret.is_empty() {
        // ring verifies the decoded tag in constant time for equal-length tags.
        let ok = jwt_key(alg, secret).is_ok_and(|key| {
            hmac::verify(&key, format!("{head}.{body}").as_bytes(), &signature).is_ok()
        });
        m["algorithm"] = json!(alg);
        m["verified"] = json!(ok);
        m["signature"] = json!(if ok { "verified" } else { "invalid" });
    }
    let now = jiff::Timestamp::now().as_second();
    m["checked_at"] = json!(now);
    for claim in ["exp", "nbf", "iat"] {
        let Some(value) = m["payload"].get(claim) else {
            continue;
        };
        let status = if let Some(seconds) = value.as_f64() {
            let delta = seconds - now as f64;
            m["seconds_from_now"][claim] = json!(delta);
            match claim {
                "exp" if delta <= 0. => {
                    warnings.push(format!("Token expired {:.0} seconds ago (exp).", -delta));
                    "expired"
                }
                "nbf" if delta > 0. => {
                    warnings.push(format!(
                        "Token not valid for another {delta:.0} seconds (nbf). Check clock skew."
                    ));
                    "not yet valid"
                }
                "iat" if delta > 0. => {
                    warnings.push(format!(
                        "Issued {delta:.0} seconds in the future (iat). Check clock skew."
                    ));
                    "future"
                }
                _ => "current",
            }
        } else {
            warnings.push(format!("Invalid {claim}. Expected Unix time in seconds."));
            "invalid"
        };
        m["time_status"][claim] = json!(status);
        if claim == "exp" {
            m["expiry"] = json!(status);
        }
    }
    if !warnings.is_empty() {
        m["warnings"] = json!(warnings);
    }
    Ok(m)
}

// Keep original keys, duplicate members, number spelling and string escapes.
pub(super) fn json(q: &Query) -> Result<Value> {
    let s = q.s("input").trim_matches([' ', '\n', '\t', '\r']);
    if !crate::convert::data::json_depth_ok(s) {
        if q.s("mode") == "validate" {
            return Ok(json!({"valid":false}));
        }
        bail!("JSON nesting exceeds 64 levels")
    }
    let valid = serde_json::from_str::<&serde_json::value::RawValue>(s);
    if q.s("mode") == "validate" {
        return Ok(json!({"valid":valid.is_ok()}));
    }
    valid.map_err(|e| document::syntax(s, e, false))?;
    let pretty = q.s("mode") != "minify";
    let mut depth = 0;
    let mut out = String::new();
    let (mut string, mut slash) = (false, false);
    let mut prev = ' ';
    for c in s.chars() {
        ensure!(out.len() <= 16 << 20, "formatted JSON exceeds 16 MiB");
        if string {
            out.push(c);
            if !slash && c == '"' {
                string = false
            }
            slash = !slash && c == '\\';
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let close = matches!(c, ']' | '}');
        if close {
            depth -= 1
        }
        let open = matches!(prev, '[' | '{');
        if pretty && (prev == ',' || open != close) {
            out.push('\n');
            out.push_str(&"  ".repeat(depth))
        }
        out.push(c);
        if pretty && c == ':' {
            out.push(' ')
        }
        if matches!(c, '[' | '{') {
            depth += 1;
        }
        string = c == '"';
        prev = c;
    }
    Ok(json!({"output":out}))
}

pub(super) fn diff(q: &Query) -> Result<Value> {
    let a = q.s("input").replace("\r\n", "\n");
    let b = q.s("other").replace("\r\n", "\n");
    fn split(s: &str) -> Vec<&str> {
        if s.is_empty() {
            vec![]
        } else {
            s.split('\n').collect()
        }
    }
    let bad = "too many lines for LCS";
    ensure!(
        a.bytes().chain(b.bytes()).filter(|&c| c == 10).count() <= 50000,
        bad
    );
    let (a, b) = (split(&a), split(&b));
    let (n, m) = (a.len(), b.len());
    ensure!(n + m <= 50000 && (n + 1) * (m + 1) <= 4000000, bad);
    let mut d = vec![0u16; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            d[at(i, j)] = if a[i] == b[j] {
                1 + d[at(i + 1, j + 1)]
            } else {
                d[at(i + 1, j)].max(d[at(i, j + 1)])
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut lines = vec![];
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            lines.push(format!("  {}", a[i]));
            i += 1;
            j += 1
        } else if i < n && (j == m || d[at(i + 1, j)] >= d[at(i, j + 1)]) {
            lines.push(format!("- {}", a[i]));
            i += 1
        } else {
            lines.push(format!("+ {}", b[j]));
            j += 1
        }
    }
    Ok(json!({"output":lines.join("\n")}))
}

#[test]
fn jwt_mac() {
    for alg in ["HS256", "HS384", "HS512"] {
        let token = jwt(&Query(
            json!({"mode":"sign","secret":"key","input":"{}","algorithm":alg}),
        ))
        .expect("jwt mac fixture");
        for (key, status) in [("key", "verified"), ("bad", "invalid"), ("", "unverified")] {
            assert_eq!(
                jwt(&Query(json!({"secret":key,"input":token["token"]}))).expect("jwt mac fixture")
                    ["signature"],
                status
            )
        }
    }
}
