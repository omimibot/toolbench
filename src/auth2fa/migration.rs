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
