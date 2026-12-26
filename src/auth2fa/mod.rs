mod migration;
use data_encoding::*;
pub use migration::migration_uri;
use ring::hmac;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zeroize::{ZeroizeOnDrop, Zeroizing};
pub const INVALID: &str = "invalid account, secret or authenticator URI";
type Result<T> = std::result::Result<T, &'static str>;
pub(crate) mod bytes {
    use super::*;
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&Zeroizing::new(BASE64.encode(b)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
        BASE64
            .decode(Zeroizing::new(String::deserialize(d)?).as_bytes())
            .map_err(serde::de::Error::custom)
    }
}
mod decimal {
    use super::*;
    pub fn serialize<S: Serializer>(v: &u64, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(v)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u64, D::Error> {
        counter(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}
pub fn counter(s: &str) -> Result<u64> {
    if s.starts_with('+') {
        return Err(INVALID);
    }
    s.parse().map_err(|_| INVALID)
}
#[derive(Default, Clone, Serialize, Deserialize, ZeroizeOnDrop)]
pub struct Account {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    pub issuer: String,
    pub kind: String,
    pub algorithm: String,
    #[serde(default)]
    pub digits: i64,
    #[serde(default)]
    pub period: i64,
    #[serde(default, with = "decimal")]
    pub counter: u64,
    #[serde(with = "bytes", default, skip_serializing_if = "Vec::is_empty")]
    pub secret: Vec<u8>,
    #[serde(
        rename = "suggestSteam",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub suggest_steam: bool,
}
impl Account {
    pub fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().into();
        self.issuer = self.issuer.trim().into();
        if self.name.is_empty()
            || self.name.len() + self.issuer.len() > 512
            || self.issuer.contains(':')
            || !(1..=512).contains(&self.secret.len())
        {
            return Err(INVALID);
        }
        if self.kind.is_empty() {
            self.kind = "totp".into()
        }
        if self.algorithm.is_empty() {
            self.algorithm = "SHA1".into()
        }
        self.algorithm.make_ascii_uppercase();
        if self.period == 0 {
            self.period = 30
        }
        if self.digits == 0 {
            self.digits = 6
        }
        if self.kind == "steam" {
            self.algorithm = "SHA1".into();
            self.period = 30;
            self.digits = 5;
            self.suggest_steam = false;
        } else if !matches!(&*self.kind, "hotp" | "totp")
            || !(6..=8).contains(&self.digits)
            || !(1..=86400).contains(&self.period)
            || !matches!(&*self.algorithm, "SHA1" | "SHA256" | "SHA512")
        {
            return Err(INVALID);
        }
        Ok(())
    }
    // Legacy vaults may contain nonstandard Steam keys. Enforce the Steam
    // shared_secret size on new imports without locking out existing vaults.
    pub fn validate_import(&mut self) -> Result<()> {
        self.validate()?;
        if self.kind == "steam" && self.secret.len() != 20 {
            return Err("Steam Guard requires a 20-byte shared secret");
        }
        Ok(())
    }
    pub fn code(&self, unix: i64) -> String {
        if self.kind != "steam" && !(1..=10).contains(&self.digits) {
            return String::new();
        }
        let c = if self.kind == "hotp" {
            self.counter
        } else if self.period > 0 && unix >= 0 {
            unix as u64 / self.period as u64
        } else {
            return String::new();
        };
        let alg = match self.algorithm.as_str() {
            "SHA256" => hmac::HMAC_SHA256,
            "SHA512" => hmac::HMAC_SHA512,
            _ => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        };
        let tag = hmac::sign(&hmac::Key::new(alg, &self.secret), &c.to_be_bytes());
        let b = tag.as_ref();
        let i = (b[b.len() - 1] & 15) as usize;
        let mut x = u32::from_be_bytes(
            b[i..i + 4]
                .try_into()
                .expect("four-byte HOTP truncation window"),
        ) & 0x7fffffff;
        if self.kind == "steam" {
            return (0..5)
                .map(|_| {
                    let ch = b"23456789BCDFGHJKMNPQRTVWXY"[(x % 26) as usize];
                    x /= 26;
                    ch as char
                })
                .collect();
        }
        format!("{x:010}")[10 - self.digits as usize..].into()
    }
    pub fn uri(&self) -> String {
        let mut label = escape(&self.name, true);
        let mut q = std::collections::BTreeMap::new();
        q.insert("secret", BASE32_NOPAD.encode(&self.secret));
        if self.issuer.is_empty() && self.name.contains(':') {
            label.insert(0, ':');
        }
        if !self.issuer.is_empty() {
            label = format!("{}:{label}", escape(&self.issuer, true));
            q.insert("issuer", escape(&self.issuer, false));
        }
        let mut kind = self.kind.as_str();
        if kind == "steam" {
            kind = "totp";
            q.insert("encoder", "steam".into());
        } else {
            if self.algorithm != "SHA1" {
                q.insert("algorithm", self.algorithm.clone());
            }
            if self.digits != 6 {
                q.insert("digits", self.digits.to_string());
            }
            if kind == "hotp" {
                q.insert("counter", self.counter.to_string());
            } else if self.period != 30 {
                q.insert("period", self.period.to_string());
            }
        }
        format!(
            "otpauth://{kind}/{label}?{}",
            q.into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&")
        )
    }
}
fn escape(s: &str, path: bool) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || path && b"$&+:=@".contains(&b) {
            out.push(b as char)
        } else if !path && b == 32 {
            out.push('+')
        } else {
            write!(out, "%{b:02X}").expect("writing to memory cannot fail")
        }
    }
    out
}
fn decode64(s: &str) -> Result<Vec<u8>> {
    let s = Zeroizing::new(
        s.bytes()
            .filter(|c| !matches!(c, b'\r' | b'\n'))
            .map(|c| match c {
                b'-' => b'+',
                b'_' => b'/',
                other => other,
            })
            .collect::<Vec<_>>(),
    );
    let enc = if s.contains(&b'=') {
        BASE64
    } else {
        BASE64_NOPAD
    };
    enc.decode(&s).ok().filter(|b| !b.is_empty()).ok_or(INVALID)
}
pub fn decode_secret(s: &str, encoding: &str) -> Result<Vec<u8>> {
    let s = Zeroizing::new(s.replace(char::is_whitespace, ""));
    if s.len() > 1024 {
        return Err(INVALID);
    }
    match encoding {
        "base64" => decode64(&s),
        "" | "base32" if !s.is_empty() => {
            let enc = if s.contains('=') {
                BASE32
            } else {
                BASE32_NOPAD
            };
            enc.decode(Zeroizing::new(s.to_ascii_uppercase()).as_bytes())
                .map_err(|_| INVALID)
        }
        _ => Err(INVALID),
    }
}
#[derive(Deserialize, ZeroizeOnDrop)]
struct MaFile {
    #[serde(default)]
    account_name: String,
    shared_secret: String,
}
fn mafile(s: &str) -> Result<Account> {
    let file: MaFile = serde_json::from_str(s).map_err(|_| INVALID)?;
    let mut a = Account::default();
    a.name = if file.account_name.trim().is_empty() {
        "Steam Guard".into()
    } else {
        file.account_name.clone()
    };
    a.kind = "steam".into();
    a.issuer = "Steam".into();
    a.secret = decode_secret(&file.shared_secret, "base64")?;
    a.validate_import()?;
    Ok(a)
}
pub fn parse(s: &str) -> Result<Account> {
    if s.len() > 8192 && !s.trim_start().starts_with('{') {
        return Err(INVALID);
    }
    preview(s)?
        .pop()
        .filter(|_| !s.trim().starts_with("otpauth-migration:"))
        .ok_or(INVALID)
}
pub fn preview(s: &str) -> Result<Vec<Account>> {
    if s.len() > 100000 {
        return Err(INVALID);
    }
    let s = s.trim();
    if s.starts_with('{') {
        return Ok(vec![mafile(s)?]);
    }
    let migration = s.starts_with("otpauth-migration://");
    let (s, fragment) = s.split_once('#').unwrap_or((s, ""));
    if (!migration && (s.len() > 8192 || !fragment.is_empty()))
        || s.chars().any(|c| c.is_ascii_control())
        || s.as_bytes().iter().enumerate().any(|(i, &b)| {
            b == b'%'
                && !s
                    .as_bytes()
                    .get(i + 1..i + 3)
                    .is_some_and(|a| a.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Err(INVALID);
    }
    let (s, query) = s.split_once('?').unwrap_or((s, ""));
    let (scheme, rest) = s.split_once("://").ok_or(INVALID)?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.contains(['@', ' '])
        || query.contains(';')
        || percent_encoding::percent_decode_str(query)
            .decode_utf8()
            .is_err()
    {
        return Err(INVALID);
    }
    let mut fields = std::collections::HashMap::new();
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if fields
            .insert(k.clone(), Zeroizing::new(v.into_owned()))
            .is_some()
            && (!migration || k == "data")
        {
            return Err(INVALID);
        }
    }
    let get = |key: &str| fields.get(key).map_or("", |s| s.as_str());
    if migration {
        if rest != "offline" {
            return Err(INVALID);
        }
        let data = Zeroizing::new(get("data").replace(' ', "+"));
        return migration::decode(&Zeroizing::new(decode64(&data)?));
    }
    let mut a = Account::default();
    a.name = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .map_err(|_| INVALID)?
        .into_owned();
    a.issuer = get("issuer").into();
    let mut secret = Zeroizing::new(get("secret").to_owned());
    let mut encoding = get("encoding");
    match scheme.to_ascii_lowercase().as_str() {
        "steam" => {
            a.kind = "steam".into();
            if a.issuer.is_empty() {
                a.issuer = "Steam".into()
            }
            if fields.contains_key("shared_secret") {
                if fields.contains_key("secret") || get("shared_secret").is_empty() {
                    return Err(INVALID);
                }
                *secret = get("shared_secret").into();
                encoding = "base64"
            }
            if secret.is_empty() {
                if fields.contains_key("secret") {
                    return Err(INVALID);
                }
                *secret = percent_encoding::percent_decode_str(rest)
                    .decode_utf8()
                    .map_err(|_| INVALID)?
                    .into_owned();
                a.name = get("account").into()
            } else if a.name.is_empty() {
                a.name = if host.is_empty() {
                    get("account").into()
                } else {
                    percent_encoding::percent_decode_str(host)
                        .decode_utf8()
                        .map_err(|_| INVALID)?
                        .into_owned()
                };
            }
            if a.name.is_empty() {
                a.name = "Steam Guard".into()
            }
        }
        "otpauth" if matches!(host, "totp" | "hotp") => {
            a.kind = host.into();
            if let Some((issuer, name)) = a.name.split_once(':') {
                if !a.issuer.is_empty() && issuer != a.issuer {
                    return Err(INVALID);
                }
                a.issuer = issuer.into();
                a.name = name.into();
            }
            a.algorithm = get("algorithm").into();
            for (k, d) in [("period", &mut a.period), ("digits", &mut a.digits)] {
                if fields.contains_key(k) {
                    *d = get(k).parse().map_err(|_| INVALID)?;
                    if *d <= 0 {
                        return Err(INVALID);
                    }
                }
            }
            if host == "hotp" {
                a.counter = counter(get("counter"))?
            }
            match get("encoder").to_ascii_lowercase().as_str() {
                "steam" if host == "totp" => a.kind = "steam".into(),
                "" => a.suggest_steam = host == "totp" && a.issuer.eq_ignore_ascii_case("steam"),
                "totp" if host == "totp" => (),
                _ => return Err(INVALID),
            }
        }
        _ => return Err(INVALID),
    }
    if a.kind == "steam"
        && (!matches!(a.digits, 0 | 5 | 6)
            || !matches!(a.period, 0 | 30)
            || !(a.algorithm.is_empty() || a.algorithm.eq_ignore_ascii_case("SHA1")))
    {
        return Err(INVALID);
    }
    if a.kind == "steam" && encoding.is_empty() {
        encoding = if secret.chars().filter(|c| !c.is_whitespace()).count() == 32 {
            "base32"
        } else {
            "base64"
        };
    }
    // Form decoding turns literal '+' in pasted Base64 into spaces.
    if encoding == "base64" && secret.contains(' ') {
        secret = Zeroizing::new(secret.replace(' ', "+"));
    }
    a.secret = decode_secret(&secret, encoding)?;
    a.validate_import()?;
    Ok(vec![a])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rfc4226_and_6238() {
        let mut a = parse("otpauth://hotp/test?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=0")
            .expect("rfc4226 and 6238 fixture");
        for (i, w) in "755224 287082 359152 969429 338314 254676 287922 162583 399871 520489"
            .split_whitespace()
            .enumerate()
        {
            a.counter = i as u64;
            assert_eq!(a.code(0), w)
        }
        a.kind = "totp".into();
        a.digits = 8;
        for (alg, n, expected) in [
            (
                "SHA1",
                20,
                "94287082 07081804 14050471 89005924 69279037 65353130",
            ),
            (
                "SHA256",
                32,
                "46119246 68084774 67062674 91819424 90698825 77737706",
            ),
            (
                "SHA512",
                64,
                "90693936 25091201 99943326 93441116 38618901 47863826",
            ),
        ] {
            a.algorithm = alg.into();
            a.secret = b"1234567890".repeat(7)[..n].into();
            for (t, w) in [
                59,
                1111111109,
                1111111111,
                1234567890,
                2000000000,
                20000000000,
            ]
            .into_iter()
            .zip(expected.split_whitespace())
            {
                assert_eq!(a.code(t), w)
            }
        }
    }
    #[test]
    fn steam() {
        for s in [
            "steam://player?shared_secret=MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=",
            "otpauth://totp/Steam:user?encoder=steam&secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
        ] {
            let a = parse(s).expect("steam fixture");
            assert_eq!(parse(&a.uri()).expect("steam fixture").uri(), a.uri());
            for (t, w) in [(0, "GG5F5"), (59, "PV9M4"), (1234567890, "VHHQY")] {
                assert_eq!(a.code(t), w)
            }
        }
        assert!(
            parse("otpauth://totp/Steam:test?secret=MZXW6")
                .expect("steam fixture")
                .suggest_steam
        )
    }
    #[test]
    fn migration_limits() {
        let prefix = "otpauth-migration://offline?data=";
        let valid = "ChAKBDEyMzQSBkdvb2dsZTAC";
        assert_eq!(
            preview(&format!("{prefix}{valid}")).expect("migration limits fixture")[0].name,
            "Google"
        );
        for b in [
            vec![10, 128],
            vec![255; 11],
            vec![10, 129, 32],
            vec![10, 1, 0],
            vec![10, 2, 48, 2],
            BASE64
                .decode(valid.as_bytes())
                .expect("migration limits fixture")
                .repeat(101),
            vec![1; 65537],
        ] {
            assert!(preview(&format!("{prefix}{}", BASE64URL_NOPAD.encode(&b))).is_err())
        }
    }
}
