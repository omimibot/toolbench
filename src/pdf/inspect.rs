use super::*;
use regex::bytes::Regex;
use serde_json::{json, Value};
pub const MAX_INSPECT: usize = 32 << 20;
fn re(s: &str) -> Regex {
    Regex::new(&format!("(?-u){s}")).expect("PDF pattern uses literals and decimal object numbers")
}
pub fn inspect(b: &[u8]) -> Result<Value> {
    let invalid = "expected a PDF up to 32 MiB";
    if b.len() > MAX_INSPECT {
        return Err(invalid.into());
    }
    let v = re(r"^%PDF-([0-9]\.[0-9])\b").captures(b).ok_or(invalid)?;
    let encrypted = re(r"/Encrypt\b").is_match(b);
    let pages = re(r"/Type\s*/Page\b").find_iter(b).count();
    let info = if encrypted { json!({}) } else { metadata(b) };
    Ok(
        json!({"version":String::from_utf8_lossy(&v[1]),"encrypted":encrypted,"pages":pages,"bytes":b.len(),"info":info}),
    )
}
fn metadata(b: &[u8]) -> Value {
    let mut out = json!({});
    let Some(r) = re(r"/Info\s*(?:([0-9]{1,10})\s+([0-9]{1,5})\s+R\b|<<)").captures(b) else {
        return out;
    };
    let start = if let Some(n) = r.get(1) {
        let Some(obj) = re(&format!(
            r"\b{}\s+{}\s+obj\s*<<",
            String::from_utf8_lossy(n.as_bytes()),
            String::from_utf8_lossy(&r[2])
        ))
        .find(b) else {
            return out;
        };
        obj.end()
    } else {
        r.get(0).expect("capture zero is the entire match").end()
    };
    let mut dict = &b[start..b.len().min(start + 65536)];
    let keys = re(r"/(Title|Author|Subject|Creator|Producer|CreationDate|ModDate)\s*([(<])");
    while let Some(k) = keys.captures(dict) {
        let pos = k.get(2).expect("required PDF string delimiter").start();
        if dict[..pos].windows(2).any(|v| v == b">>") {
            break;
        }
        let Some((s, n)) = string(&dict[pos..]) else {
            break;
        };
        out[std::str::from_utf8(&k[1]).expect("metadata keys match ASCII literals")] = s.into();
        dict = &dict[pos + n..]
    }
    out
}
fn string(b: &[u8]) -> Option<(String, usize)> {
    let mut i = 1;
    let mut data = vec![];
    if b[0] == 60 {
        let end = b.iter().position(|&v| v == 62)?;
        let mut hex: Vec<_> = b[1..end]
            .iter()
            .copied()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if hex.len() % 2 != 0 {
            hex.push(48)
        }
        data = data_encoding::HEXLOWER_PERMISSIVE.decode(&hex).ok()?;
        i = end + 1
    } else {
        let mut depth = 1;
        while depth > 0 {
            let mut c = *b.get(i)?;
            i += 1;
            match c {
                40 => depth += 1,
                41 => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                92 => {
                    c = *b.get(i)?;
                    i += 1;
                    c = match c {
                        10 | 13 => {
                            if c == 13 && b.get(i) == Some(&10) {
                                i += 1
                            }
                            continue;
                        }
                        b'n' => 10,
                        b't' => 9,
                        b'r' => 13,
                        b'b' => 8,
                        b'f' => 12,
                        48..=55 => {
                            c -= 48;
                            for _ in 0..2 {
                                if let Some(&d @ 48..=55) = b.get(i) {
                                    c = c.wrapping_mul(8) + (d - 48);
                                    i += 1
                                } else {
                                    break;
                                }
                            }
                            c
                        }
                        _ => c,
                    }
                }
                _ => {}
            }
            data.push(c)
        }
    }
    let s = if data.starts_with(&[254, 255]) {
        String::from_utf16_lossy(
            &data[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_be_bytes([v[0], v[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(&data).into_owned()
    };
    Some((s, i))
}
