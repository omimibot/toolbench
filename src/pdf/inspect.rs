use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const MAX_INSPECT: usize = 32 << 20;
const INVALID: &str = "invalid or truncated PDF object";
const LIMIT: &str = "PDF inspection budget exceeded";
type Id = (usize, usize);

fn space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}
fn delimiter(b: u8) -> bool {
    space(b) || b"()<>[]{}/%".contains(&b)
}
fn number(b: &[u8]) -> Option<usize> {
    if b.len() > 10 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(b).ok()?.parse().ok()
}

// Borrow tokens from the input. Only decode strings selected by the trailer.
struct Scanner<'a> {
    rest: &'a [u8],
    tokens: usize,
}
#[derive(Default)]
struct Dict<'a> {
    kind: &'a [u8],
    length: Option<usize>,
    fields: Vec<(&'static str, &'a [u8])>,
    info: Option<Id>,
    direct: Option<Value>,
    encrypted: bool,
}
impl Dict<'_> {
    fn metadata(&self) -> Value {
        let mut out = json!({});
        for &(key, raw) in &self.fields {
            if let Some(value) = string(raw) {
                out[key] = value.into()
            }
        }
        out
    }
}
impl<'a> Scanner<'a> {
    fn next(&mut self) -> Result<&'a [u8]> {
        self.tokens = self.tokens.checked_sub(1).ok_or(LIMIT)?;
        loop {
            self.rest = self.rest.trim_ascii_start();
            if self.rest.starts_with(b"%") {
                let end = self
                    .rest
                    .iter()
                    .position(|c| matches!(c, 10 | 13))
                    .unwrap_or(self.rest.len());
                self.rest = &self.rest[end..];
            } else if let Some(rest) = self.rest.strip_prefix(&[0]) {
                self.rest = rest;
            } else {
                break;
            }
        }
        let b = self.rest;
        let Some(&first) = b.first() else {
            return Ok(b);
        };
        let n = match first {
            b'(' => {
                let (mut i, mut depth) = (1, 1);
                while depth > 0 {
                    match b.get(i).ok_or(INVALID)? {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => (),
                    }
                    i += 1;
                }
                i
            }
            b'<' | b'>' if b.get(1) == Some(&first) => 2,
            b'<' => b.iter().position(|&c| c == b'>').ok_or(INVALID)? + 1,
            b'/' => 1 + b[1..].iter().take_while(|&&c| !delimiter(c)).count(),
            c if delimiter(c) => 1,
            _ => b.iter().take_while(|&&c| !delimiter(c)).count(),
        };
        self.rest = &b[n..];
        Ok(&b[..n])
    }
    fn value(&mut self, token: &'a [u8], depth: usize) -> Result<Option<Id>> {
        if depth > 48 {
            return Err(LIMIT.into());
        }
        match token {
            b"<<" => {
                self.dict(depth + 1)?;
            }
            b"[" => loop {
                let item = self.next()?;
                if item == b"]" {
                    break;
                }
                self.value(item, depth + 1)?;
            },
            b"" | b">>" | b"]" | b"endobj" | b"stream" => return Err(INVALID.into()),
            _ => {
                if let Some(n) = number(token) {
                    let save = self.rest;
                    if let Some(g) = number(self.next()?) {
                        if self.next()? == b"R" {
                            return Ok(Some((n, g)));
                        }
                    }
                    self.rest = save;
                }
            }
        }
        Ok(None)
    }
    fn dict(&mut self, depth: usize) -> Result<Dict<'a>> {
        if depth > 48 {
            return Err(LIMIT.into());
        }
        let mut d = Dict::default();
        loop {
            let key = self.next()?;
            if key == b">>" {
                return Ok(d);
            }
            if !key.starts_with(b"/") {
                return Err(INVALID.into());
            }
            let v = self.next()?;
            if depth == 0 && key == b"/Info" && v == b"<<" {
                d.direct = Some(self.dict(depth + 1)?.metadata());
                continue;
            }
            let id = self.value(v, depth)?;
            match key {
                b"/Type" => d.kind = v,
                b"/Length" if id.is_none() => d.length = Some(number(v).ok_or(INVALID)?),
                b"/Info" => d.info = id,
                b"/Encrypt" => d.encrypted = v != b"null",
                _ if depth <= 1 && v.len() <= 65536 && matches!(v.first(), Some(b'(' | b'<')) => {
                    for k in [
                        "Title",
                        "Author",
                        "Subject",
                        "Creator",
                        "Producer",
                        "CreationDate",
                        "ModDate",
                    ] {
                        if &key[1..] == k.as_bytes() && d.fields.len() < 7 {
                            d.fields.push((k, v))
                        }
                    }
                }
                _ => (),
            }
        }
    }
    fn stream(&mut self, length: Option<usize>) -> Result<()> {
        let b = self
            .rest
            .strip_prefix(b"\r\n")
            .or_else(|| self.rest.strip_prefix(b"\n"))
            .or_else(|| self.rest.strip_prefix(b"\r"))
            .ok_or(INVALID)?;
        // Indirect lengths can point forward. Require a line-delimited terminator.
        let n = if let Some(n) = length {
            n
        } else {
            b.windows(10)
                .enumerate()
                .find(|(i, w)| {
                    (*i == 0 || matches!(b[i - 1], 10 | 13))
                        && w.starts_with(b"endstream")
                        && space(w[9])
                })
                .map(|(i, _)| i)
                .ok_or(INVALID)?
        };
        self.rest = b.get(n..).ok_or(INVALID)?;
        if self.next()? != b"endstream" {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

pub fn inspect_file(path: &std::path::Path) -> Result<Value> {
    use std::io::Read;
    let limit = MAX_INSPECT as u64;
    if !path
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= limit)
    {
        return Err("expected one readable regular PDF up to 32 MiB".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(convert::err)?;
    inspect(&bytes)
}

pub fn inspect(b: &[u8]) -> Result<Value> {
    let invalid = "expected a PDF up to 32 MiB";
    if b.len() > MAX_INSPECT
        || !b.starts_with(b"%PDF-")
        || !matches!(b.get(5..8), Some([b'0'..=b'9', b'.', b'0'..=b'9']))
        || !b.get(8).is_some_and(|&c| space(c))
    {
        return Err(invalid.into());
    }
    let mut s = Scanner {
        rest: &b[8..],
        tokens: 2_000_000,
    };
    let mut objects = HashMap::new();
    let (mut count, mut encrypted, mut info, mut direct) = (0, false, None, None);
    let (mut prev, mut last) = (None, None);
    loop {
        let token = s.next()?;
        let d = match token {
            b"" => break,
            b"trailer" => {
                if s.next()? != b"<<" {
                    return Err(INVALID.into());
                }
                s.dict(0)?
            }
            b"obj" => {
                count += 1;
                if count > 100_000 {
                    return Err(LIMIT.into());
                }
                let id = (prev.ok_or(INVALID)?, last.ok_or(INVALID)?);
                let v = s.next()?;
                let d = if v == b"<<" {
                    s.dict(0)?
                } else {
                    s.value(v, 0)?;
                    Dict::default()
                };
                let mut end = s.next()?;
                if end == b"stream" {
                    s.stream(d.length)?;
                    end = s.next()?;
                }
                if end != b"endobj" {
                    return Err(INVALID.into());
                }
                if d.kind != b"/XRef" {
                    objects.insert(id, d);
                    prev = None;
                    last = None;
                    continue;
                }
                d
            }
            b"/Encrypt" => {
                encrypted = true;
                continue;
            }
            b"stream" | b"endobj" => return Err(INVALID.into()),
            _ => {
                prev = last;
                last = number(token);
                continue;
            }
        };
        encrypted |= d.encrypted;
        if d.info.is_some() || d.direct.is_some() {
            info = d.info;
            direct = d.direct
        }
        prev = None;
        last = None;
    }
    if count == 0 {
        return Err(INVALID.into());
    }
    let pages = objects.values().filter(|d| d.kind == b"/Page").count();
    let info = if encrypted {
        json!({})
    } else {
        direct
            .or_else(|| info.and_then(|id| objects.get(&id).map(Dict::metadata)))
            .unwrap_or_else(|| json!({}))
    };
    Ok(
        json!({"version":String::from_utf8_lossy(&b[5..8]),"encrypted":encrypted,"pages":pages,"bytes":b.len(),"info":info}),
    )
}
fn string(b: &[u8]) -> Option<String> {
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
    } else {
        let mut i = 1;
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
        if !data.len().is_multiple_of(2) {
            return None;
        }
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
    Some(s)
}

#[test]
fn indirect_stream_and_inline_info() -> Result<()> {
    let doc=b"%PDF-1.6\n1 0 obj <</Length 2 0 R>> stream\r\n/Type /Page\r\nendstream\nendobj\n2 0 obj 11 endobj\ntrailer << /Info << /Title <FEFF41> /Producer (ok) >> >>";
    let report = inspect(doc)?;
    assert_eq!(report["pages"], 0);
    assert_eq!(report["info"], json!({"Producer":"ok"}));
    Ok(())
}
