use super::*;
use std::sync::LazyLock;
pub(super) fn qr(q: &Query) -> Result<Value> {
    let get = |k| {
        if q.s(k).is_empty() {
            q.s("input")
        } else {
            q.s(k)
        }
    };
    let esc = |k| {
        let mut s = String::new();
        for c in q.s(k).chars() {
            if "\\;,:\"".contains(c) {
                s.push('\\')
            }
            s.push(c)
        }
        s
    };
    let mut p = q.s("input").to_string();
    match q.s("mode") {
        "text" | "url" => (),
        "wifi" => {
            ensure!(!q.s("ssid").is_empty(), "SSID required");
            let sec = match q.s("security") {
                "" => "WPA",
                s @ ("WPA" | "WEP" | "nopass") => s,
                _ => bail!("invalid Wi-Fi security"),
            };
            p = format!("WIFI:T:{sec};S:{};", esc("ssid"));
            if sec != "nopass" {
                p += &format!("P:{};", esc("password"))
            }
            if q.b("hidden") {
                p += "H:true;"
            }
            p.push(';')
        }
        "tel" => {
            if !get("phone").is_empty() {
                p = format!("tel:{}", get("phone"))
            }
        }
        "mailto" => {
            let email = get("email");
            if !email.is_empty() {
                p = "mailto:".into();
                for c in email.bytes() {
                    if c.is_ascii_alphanumeric() || b"-_.~$&:=@".contains(&c) {
                        p.push(c as char)
                    } else {
                        p += &format!("%{c:02X}")
                    }
                }
                let mut sep = '?';
                for k in ["body", "subject"] {
                    if !q.s(k).is_empty() {
                        p += &format!("{sep}{k}={}", url_escape(q.s(k)).replace('+', "%20"));
                        sep = '&'
                    }
                }
            }
        }
        "mecard" => {
            ensure!(!q.s("name").is_empty(), "contact name required");
            p = format!("MECARD:N:{};", esc("name"));
            for (k, label) in [("phone", "TEL"), ("email", "EMAIL")] {
                if !q.s(k).is_empty() {
                    p += &format!("{label}:{};", esc(k))
                }
            }
            p.push(';')
        }
        _ => bail!("unknown QR mode"),
    }
    ensure!(!p.is_empty(), "empty payload");
    let code = crate::qrcode::encode(p.as_bytes()).map_err(anyhow::Error::msg)?;
    let png = BASE64.encode(&code.png(8).map_err(anyhow::Error::msg)?);
    Ok(
        json!({"payload":p,"version":code.version,"png":format!("data:image/png;base64,{png}"),"svg":code.svg()}),
    )
}

static PROPERTY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[-a-zA-Z_][-a-zA-Z_0-9]*$").expect("valid static regex"));
fn tokens(s: &str) -> Result<Vec<&str>> {
    let b = s.as_bytes();
    let (mut start, mut i, mut depth, mut quote) = (0, 0, 0, 0);
    let mut out = vec![];
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            i += 1
        } else if quote != 0 {
            if c == quote {
                quote = 0
            }
        } else if matches!(c, b'"' | b'\'') {
            quote = c
        } else if b[i..].starts_with(b"/*") {
            let end = s[i + 2..]
                .find("*/")
                .ok_or_else(|| anyhow!("unclosed comment"))?
                + i
                + 4;
            if depth == 0 {
                out.extend([&s[start..i], &s[i..end]]);
                start = end
            }
            i = end;
            continue;
        } else if c == b'(' {
            depth += 1
        } else if c == b')' {
            depth -= 1;
            ensure!(depth >= 0, "unexpected closing parenthesis")
        } else if depth == 0 && b"{};,: \t\r\n\x0c".contains(&c) {
            out.extend([&s[start..i], &s[i..i + 1]]);
            start = i + 1
        }
        i += 1
    }
    ensure!(depth == 0 && quote == 0, "unclosed CSS value");
    out.push(&s[start..]);
    out.retain(|t| !t.is_empty());
    Ok(out)
}

pub(super) fn css(q: &Query) -> Result<Value> {
    let pretty = match q.s("mode") {
        "" | "beautify" => true,
        "minify" => false,
        _ => bail!("choose beautify or minify"),
    };
    let s = q.s("input");
    let mut out = String::new();
    let mut depth = 0usize;
    let (mut space, mut newline, mut first) = (false, false, "");
    let bad = "empty, unbalanced or oversized CSS";
    let tokens = tokens(s)?;
    for group in tokens.split_inclusive(|t| matches!(*t, "{" | "}" | ";")) {
        let decl = depth > 0 && group.last() != Some(&"{");
        for &t in group {
            if t.trim().is_empty() {
                space = pretty || first != "," && (first != ":" || !decl);
                continue;
            }
            if t == "}" {
                depth = depth.checked_sub(1).ok_or_else(|| anyhow!(bad))?;
                newline = pretty
            }
            ensure!(depth <= 64 && out.len() <= 4 << 20, bad);
            if !out.is_empty() {
                if newline {
                    out.push('\n');
                    out += &"  ".repeat(depth)
                } else if pretty && t == "{"
                    || space && !matches!(t, "{" | "}" | ";" | ",") && !first.is_empty()
                {
                    out.push(' ')
                }
            }
            out += t;
            newline = false;
            space = false;
            match t {
                "{" | "}" | ";" => {
                    if t == "{" {
                        depth += 1
                    }
                    newline = pretty;
                    first = ""
                }
                "," => {
                    space = pretty;
                    first = ","
                }
                ":" => {
                    space = pretty && decl && PROPERTY.is_match(first);
                    first = ":"
                }
                _ => first = if first.is_empty() { t } else { "+" },
            }
        }
    }
    ensure!(!out.is_empty() && depth == 0, bad);
    Ok(json!({
        "output": out,
        "original_bytes": s.len(),
        "output_bytes": out.len(),
        "savings_percent": 100.*(s.len() as f64-out.len() as f64)/s.len() as f64
    }))
}

fn camel(s: &str) -> String {
    if s.starts_with("--") {
        return ascii::go_quote(s);
    }
    let s = if s.starts_with("-ms-") { &s[1..] } else { s };
    let mut out = String::new();
    for (i, v) in s.split('-').enumerate() {
        if i > 0 && !v.is_empty() {
            let mut chars = v.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
                out += chars.as_str()
            }
        } else {
            out += v
        }
    }
    out
}

fn style(s: &str) -> Result<String> {
    let s = html_escape::decode_html_entities(s).into_owned() + ";";
    let mut fields = vec![];
    let mut buf = String::new();
    for t in tokens(&s)? {
        if t == ";" {
            if let Some((k, v)) = buf.split_once(':') {
                if PROPERTY.is_match(k.trim()) {
                    fields.push(format!(
                        "{}: {}",
                        camel(k.trim()),
                        ascii::go_quote(v.trim())
                    ))
                }
            }
            buf.clear()
        } else if !t.starts_with("/*") {
            buf += t
        }
    }
    Ok("{{ ".to_owned() + &fields.join(", ") + " }}")
}

pub(super) fn jsx(q: &Query) -> Result<Value> {
    let tag = Regex::new(r"^</?([a-zA-Z][a-zA-Z0-9_:.-]*)")?;
    let attr = Regex::new(r"^[a-zA-Z_:][a-zA-Z0-9_:.-]*")?;
    let void =
        Regex::new("(?i)^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$")?;
    let bad = "invalid or incomplete markup";
    let mut s = q.s("input");
    let mut out = String::new();
    let ws = [' ', '\t', '\r', '\n'];
    while !s.is_empty() {
        if let Some(comment) = s.strip_prefix("<!--") {
            let (text, rest) = comment.split_once("-->").ok_or_else(|| anyhow!(bad))?;
            out += "{/*";
            out += &text.replace("*/", "* /");
            out += "*/}";
            s = rest;
            continue;
        }
        if s.starts_with("<?") || s.starts_with("<!") {
            s = s.split_once('>').ok_or_else(|| anyhow!(bad))?.1;
            continue;
        }
        if !s.starts_with('<') {
            let n = s.find('<').unwrap_or(s.len());
            out += &s[..n]
                .replace('{', "&#123;")
                .replace('}', "&#125;")
                .replace('>', "&gt;");
            s = &s[n..];
            continue;
        }
        let m = tag.captures(s).ok_or_else(|| anyhow!(bad))?;
        out += &m[0];
        s = &s[m[0].len()..];
        loop {
            s = s.trim_start_matches(ws);
            if let Some(rest) = s.strip_prefix("/>") {
                out += " />";
                s = rest;
                break;
            }
            if let Some(rest) = s.strip_prefix('>') {
                if !m[0].starts_with("</") && void.is_match(&m[1]) {
                    out += " /"
                }
                out.push('>');
                s = rest;
                break;
            }
            let key = attr.find(s).ok_or_else(|| anyhow!(bad))?.as_str();
            s = s[key.len()..].trim_start_matches(ws);
            let lower = key.to_ascii_lowercase();
            out.push(' ');
            out += &react_name(key, &lower);
            let Some(rest) = s.strip_prefix('=') else {
                continue;
            };
            s = rest.trim_start_matches(ws);
            let v;
            if s.starts_with(['\'', '"']) {
                (v, s) = s[1..].split_once(&s[..1]).ok_or_else(|| anyhow!(bad))?
            } else {
                let mut n = s
                    .find([' ', '\t', '\r', '\n', '>'])
                    .filter(|&n| n > 0)
                    .ok_or_else(|| anyhow!(bad))?;
                if s[n..].starts_with('>') && s[..n].ends_with('/') {
                    n -= 1
                }
                (v, s) = s.split_at(n)
            }
            out.push('=');
            if lower == "style" {
                out += &style(v)?
            } else {
                out.push('"');
                out += &v.replace('"', "&quot;");
                out.push('"')
            }
        }
    }
    Ok(json!({"output":out}))
}

#[test]
fn react() {
    let v = jsx(&Query(
        json!({"input":"<label for=a style=\"font-size: 2em\"><input readonly>{x}</label>"}),
    ))
    .expect("react fixture");
    assert_eq!(v["output"],"<label htmlFor=\"a\" style={{ fontSize: \"2em\" }}><input readOnly />&#123;x&#125;</label>");
    assert!(tokens("a{color:rgb(").is_err());
}

fn react_name(key: &str, lower: &str) -> String {
    match lower {
        "class" => "className",
        "for" => "htmlFor",
        "tabindex" => "tabIndex",
        "viewbox" => "viewBox",
        "readonly" => "readOnly",
        "maxlength" => "maxLength",
        "colspan" => "colSpan",
        "rowspan" => "rowSpan",
        "autocomplete" => "autoComplete",
        "autofocus" => "autoFocus",
        "srcset" => "srcSet",
        "contenteditable" => "contentEditable",
        "crossorigin" => "crossOrigin",
        "accept-charset" => "acceptCharset",
        "http-equiv" => "httpEquiv",
        "xlink:href" => "xlinkHref",
        "xmlns:xlink" => "xmlnsXlink",
        "xml:space" => "xmlSpace",
        "preserveaspectratio" => "preserveAspectRatio",
        "gradientunits" => "gradientUnits",
        "gradienttransform" => "gradientTransform",
        "markerwidth" => "markerWidth",
        "markerheight" => "markerHeight",
        "refx" => "refX",
        "refy" => "refY",
        "clippathunits" => "clipPathUnits",
        _ if lower.starts_with("data-") || lower.starts_with("aria-") => key,
        _ => return camel(key),
    }
    .into()
}

#[test]
fn qr_payloads() {
    for (q, payload) in [
        (
            json!({"mode":"mailto","email":"a+b@x.org","subject":"hello world"}),
            "mailto:a%2Bb@x.org?subject=hello%20world",
        ),
        (json!({"mode":"tel","phone":"+123"}), "tel:+123"),
        (
            json!({"mode":"mecard","name":"Test","phone":"012"}),
            "MECARD:N:Test;TEL:012;;",
        ),
        (
            json!({"mode":"wifi","ssid":"a;b","password":"a:b","hidden":true}),
            r"WIFI:T:WPA;S:a\;b;P:a\:b;H:true;;",
        ),
        (json!({"mode":"text","input":"<script>"}), "<script>"),
    ] {
        let v = qr(&Query(q)).expect("qr payloads fixture");
        assert_eq!(v["payload"], payload);
        assert!(!v["svg"]
            .as_str()
            .expect("expected string")
            .contains("<script>"));
    }
}
