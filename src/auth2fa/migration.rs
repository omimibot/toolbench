use super::*;
fn number(w: &mut &[u8]) -> Result<u64> {
    let mut n = 0;
    for i in 0..10 {
        let (&b, rest) = w.split_first().ok_or(INVALID)?;
        *w = rest;
        if (i == 9 && b > 1) || (i > 0 && b == 0) {
            return Err(INVALID);
        }
        n |= u64::from(b & 127) << (7 * i);
        if b < 128 {
            return Ok(n);
        }
    }
    Err(INVALID)
}
fn field<'a>(w: &mut &'a [u8]) -> Result<(u64, u64, u64, &'a [u8])> {
    let tag = number(w)?;
    if !(8..1 << 32).contains(&tag) {
        return Err(INVALID);
    }
    let k = tag >> 3;
    let typ = tag & 7;
    let len = match typ {
        0 => return Ok((k, typ, number(w)?, &[])),
        1 => 8,
        2 => number(w)?,
        5 => 4,
        _ => return Err(INVALID),
    };
    if len > 4096 || len > w.len() as u64 {
        return Err(INVALID);
    }
    let (p, rest) = w.split_at(len as usize);
    *w = rest;
    Ok((k, typ, 0, p))
}
fn account(mut w: &[u8]) -> Result<Account> {
    let mut a = Account::default();
    let mut seen = 0;
    while !w.is_empty() {
        let (k, t, v, p) = field(&mut w)?;
        if k > 7 {
            continue;
        }
        if seen & (1 << k) != 0 || t != if k <= 3 { 2 } else { 0 } {
            return Err(INVALID);
        }
        seen |= 1 << k;
        match k {
            1 => a.secret = p.into(),
            2 | 3 => {
                let s = std::str::from_utf8(p).map_err(|_| INVALID)?.into();
                if k == 2 {
                    a.name = s
                } else {
                    a.issuer = s
                }
            }
            4 if v <= 3 => a.algorithm = ["SHA1", "SHA1", "SHA256", "SHA512"][v as usize].into(),
            5 if v <= 2 => {
                if v == 2 {
                    a.digits = 8
                }
            }
            6 if v == 1 || v == 2 => a.kind = if v == 1 { "hotp" } else { "totp" }.into(),
            7 if v < 1 << 63 => a.counter = v,
            _ => return Err(INVALID),
        }
    }
    if a.kind.is_empty() {
        return Err(INVALID);
    }
    if !a.issuer.is_empty() {
        if let Some(n) = a.name.strip_prefix(&format!("{}:", a.issuer)) {
            a.name = n.into()
        }
    }
    a.suggest_steam = a.kind == "totp" && a.issuer.eq_ignore_ascii_case("steam");
    a.validate()?;
    Ok(a)
}
pub(super) fn decode(mut w: &[u8]) -> Result<Vec<Account>> {
    if w.len() > 65536 {
        return Err(INVALID);
    }
    let mut out = vec![];
    while !w.is_empty() {
        let (k, t, _, p) = field(&mut w)?;
        if k == 1 {
            if t != 2 || out.len() >= 100 {
                return Err(INVALID);
            }
            out.push(account(p)?)
        } else if k <= 5 && t != 0 {
            return Err(INVALID);
        }
    }
    if out.is_empty() {
        return Err(INVALID);
    }
    Ok(out)
}

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn bytes_field(out: &mut Vec<u8>, field: u8, data: &[u8]) {
    out.push(field << 3 | 2);
    varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// One self-contained Google Authenticator payload. Never silently downgrade
/// Steam, seven-digit codes or custom periods to ordinary six-digit TOTP.
pub fn migration_uri(accounts: &[&Account]) -> Result<String> {
    if !(1..=100).contains(&accounts.len()) {
        return Err("select 1–100 accounts");
    }
    let mut out = Zeroizing::new(Vec::with_capacity(65536));
    for a in accounts {
        let mut a = (*a).clone();
        a.validate()?;
        if a.kind == "steam"
            || a.digits == 7
            || (a.kind == "totp" && a.period != 30)
            || a.counter > i64::MAX as u64
        {
            return Err("unsupported migration settings, use individual account export");
        }
        let mut entry = Zeroizing::new(Vec::with_capacity(2048));
        bytes_field(&mut entry, 1, &a.secret);
        if a.issuer.is_empty() {
            bytes_field(&mut entry, 2, a.name.as_bytes());
        } else {
            bytes_field(&mut entry, 2, format!("{}:{}", a.issuer, a.name).as_bytes());
            bytes_field(&mut entry, 3, a.issuer.as_bytes());
        }
        let algorithm = match a.algorithm.as_str() {
            "SHA1" => 1,
            "SHA256" => 2,
            "SHA512" => 3,
            _ => return Err(INVALID),
        };
        entry.extend([
            32,
            algorithm,
            40,
            if a.digits == 8 { 2 } else { 1 },
            48,
            if a.kind == "hotp" { 1 } else { 2 },
        ]);
        if a.kind == "hotp" {
            entry.push(56);
            varint(&mut entry, a.counter);
        }
        if out.len() + entry.len() + 16 > 65536 {
            return Err("migration too large, select fewer accounts");
        }
        bytes_field(&mut out, 1, &entry);
    }
    // version, batch size, index, random positive int32 batch ID
    out.extend([16, 1, 24, 1, 32, 0, 40]);
    varint(
        &mut out,
        u64::from(getrandom::u32().map_err(|_| "OS randomness unavailable")? & 0x7fffffff),
    );
    let data = Zeroizing::new(BASE64.encode(&out));
    let uri = format!(
        "otpauth-migration://offline?data={}",
        percent_encoding::utf8_percent_encode(&data, percent_encoding::NON_ALPHANUMERIC)
    );
    if uri.len() > 100000 {
        return Err("migration too large, select fewer accounts");
    }
    Ok(uri)
}
