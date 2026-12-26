use super::*;
use data_encoding::BASE64URL_NOPAD;
fn escape(s: &str, fmt: &str, undo: bool) -> Result<String> {
    let bad = "invalid escaped string or format";
    let shell = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let regex = |s: &str| {
        let mut v = String::new();
        for c in s.chars() {
            if r"\.+*?()|[]{}^$".contains(c) {
                v.push('\\')
            }
            v.push(c)
        }
        v
    };
    Ok(match (fmt, undo) {
        ("json", false) => literal(s),
        ("go", false) => go_quote(s),
        ("go", true) => unquote(s).ok_or_else(|| anyhow!("invalid syntax"))?,
        ("json", true) if s.starts_with('"') => {
            serde_json::from_str(s).map_err(|e| document::syntax(s, e, false))?
        }
        ("url", false) => url_escape(s),
        ("url", true) => String::from_utf8_lossy(&codecs::unescape(s.as_bytes())?).into(),
        ("html", false) => html(s),
        ("html", true) => html_escape::decode_html_entities(s).into_owned(),
        ("base64url", false) => BASE64URL_NOPAD.encode(s.as_bytes()),
        ("base64url", true) => String::from_utf8_lossy(&devutil::decode_url(s)?).into(),
        ("regex", false) => regex(s),
        ("regex", true) => {
            let mut v = String::new();
            let mut it = s.chars();
            while let Some(c) = it.next() {
                v.push(if c == '\\' {
                    it.next().ok_or_else(|| anyhow!(bad))?
                } else {
                    c
                })
            }
            ensure!(regex(&v) == s, bad);
            v
        }
        ("shell", false) => shell(s),
        ("shell", true) if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') => {
            let v = s[1..s.len() - 1].replace("'\\''", "'");
            ensure!(shell(&v) == s, bad);
            v
        }
        _ => bail!(bad),
    })
}

pub(super) fn ascii(q: &Query) -> Result<Value> {
    let (s, mode, style) = (q.s("input"), q.s("mode"), q.s("style"));
    if matches!(mode, "escape" | "unescape") {
        return Ok(json!({"output":escape(s,q.s("format"),mode=="unescape")?}));
    }
    ensure!(
        matches!(mode, "" | "banner") && (1..=256).contains(&s.len()) && crate::bitmap::valid(s),
        "expected 1–256 printable ASCII characters"
    );
    let w = s.len() * 6 - 1;
    let scale = match style {
        "block" | "" => 2,
        "boxed" | "double" | "compact" => 1,
        _ => bail!("invalid banner style"),
    };
    let mut rows: Vec<String> = (0..7)
        .map(|y| {
            (0..w * scale)
                .map(|x| {
                    if crate::bitmap::pixel(s, x / scale, y) {
                        '#'
                    } else {
                        ' '
                    }
                })
                .collect()
        })
        .collect();
    if matches!(style, "boxed" | "double") {
        let (edge, side) = if style == "boxed" {
            (format!("+{}+", "-".repeat(w + 2)), "|")
        } else {
            (format!("++{}++", "=".repeat(w + 2)), "||")
        };
        for row in &mut rows {
            *row = format!("{side} {row} {side}")
        }
        rows.insert(0, edge.clone());
        rows.push(edge)
    }
    Ok(json!({"output":rows.join("\n")}))
}

#[test]
fn roundtrip() {
    for fmt in ["json", "go", "url", "html", "regex", "shell", "base64url"] {
        let s = "a'\\\n&+/.*😀";
        assert_eq!(
            escape(
                &escape(s, fmt, false).expect("roundtrip fixture"),
                fmt,
                true
            )
            .expect("roundtrip fixture"),
            s
        )
    }
}

pub(super) fn go_quote(s: &str) -> String {
    use std::fmt::Write;
    static NONPRINT: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"[\pC\pZ]").expect("valid static regex"));
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\x07' => out += "\\a",
            '\x08' => out += "\\b",
            '\x0c' => out += "\\f",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '\x0b' => out += "\\v",
            '\0'..='\x1f' | '\x7f' => {
                write!(out, "\\x{:02x}", c as u32).expect("writing to memory cannot fail")
            }
            _ if !c.is_ascii() && NONPRINT.is_match(c.encode_utf8(&mut [0; 4])) => {
                if c as u32 <= 0xffff {
                    write!(out, "\\u{:04x}", c as u32).expect("writing to memory cannot fail")
                } else {
                    write!(out, "\\U{:08x}", c as u32).expect("writing to memory cannot fail")
                }
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn unquote(s: &str) -> Option<String> {
    let mut chars = s.chars();
    let quote = chars.next()?;
    if !matches!(quote, '\'' | '"' | '`') || chars.next_back() != Some(quote) {
        return None;
    }
    if quote == '`' {
        return (!chars.as_str().contains(quote)).then(|| chars.as_str().replace('\r', ""));
    }
    let mut bytes = Vec::new();
    let mut count = 0;
    while let Some(c) = chars.next() {
        count += 1;
        let c = match c {
            '\n' => return None,
            c if c == quote => return None,
            '\\' => match chars.next()? {
                'a' => '\x07',
                'b' => '\x08',
                'f' => '\x0c',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'v' => '\x0b',
                c if c == quote || c == '\\' => c,
                c @ ('0'..='7' | 'x' | 'u' | 'U') => {
                    let (base, n, mut v) = match c {
                        'x' => (16, 2, 0),
                        'u' => (16, 4, 0),
                        'U' => (16, 8, 0),
                        _ => (8, 2, c.to_digit(8)?),
                    };
                    for _ in 0..n {
                        v = v * base + chars.next()?.to_digit(base)?
                    }
                    if n == 2 {
                        bytes.push(u8::try_from(v).ok()?);
                        continue;
                    }
                    char::from_u32(v)?
                }
                _ => return None,
            },
            _ => c,
        };
        bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    (quote != '\'' || count == 1).then(|| String::from_utf8_lossy(&bytes).into_owned())
}
