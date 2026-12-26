use super::{csv, err, Result};
use serde_json::{json, Map, Value as V};
use std::collections::HashSet;
const LARGE: &str = "document is too deeply nested or too large to format";
// Bound nesting before deserialization, including RawValue and duplicate keys.
// Syntax checking remains the parser's responsibility.
pub(crate) fn json_depth_ok(s: &str) -> bool {
    let mut bytes = s.bytes();
    let mut depth = 0usize;
    while let Some(b) = bytes.next() {
        match b {
            b'"' => {
                while let Some(c) = bytes.next() {
                    match c {
                        b'\\' => {
                            bytes.next();
                        }
                        b'"' => break,
                        _ => {}
                    }
                }
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > 64 {
                    return false;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}
fn budget(v: &V, d: usize, n: &mut usize) -> Result<()> {
    if d > 64 {
        return Err(LARGE.into());
    }
    *n = n.checked_sub(8 + d * 2).ok_or(LARGE)?;
    match v {
        V::Array(a) => {
            for x in a {
                budget(x, d + 1, n)?
            }
        }
        V::Object(m) => {
            for (k, x) in m {
                *n = n.checked_sub(k.len()).ok_or(LARGE)?;
                budget(x, d + 1, n)?
            }
        }
        _ => {}
    }
    Ok(())
}
fn escaped(s: String) -> String {
    s.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
fn literal(v: &V) -> String {
    escaped(v.to_string())
}
pub fn convert(from: &str, to: &str, s: &str) -> Result<String> {
    if s.len() > 1 << 20 {
        return Err("input exceeds 1 MiB".into());
    }
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let v = match from {
        "json" if !json_depth_ok(s) => return Err(LARGE.into()),
        "json" => serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))?,
        "csv" | "markdown" => rows(s, from)?,
        "env" | "toml" => assign(s, from)?,
        "yaml" => yaml(s)?,
        _ => return Err("unknown source format".into()),
    };
    let mut n = 16 << 20;
    budget(&v, 0, &mut n)?;
    let mut out = String::new();
    match to {
        "json" => out = escaped(serde_json::to_string_pretty(&v).map_err(err)?),
        "csv" | "markdown" => table(&mut out, &v, to)?,
        "yaml" => write_yaml(&mut out, &v, "")?,
        "toml" | "env" => write_map(
            &mut out,
            v.as_object().ok_or("expected a top-level map")?,
            to,
            "",
        )?,
        _ => return Err("unknown destination format".into()),
    }
    Ok(out)
}
fn cells(s: &str) -> Vec<String> {
    let mut r = vec![];
    let mut b = String::new();
    let mut it = s
        .trim()
        .strip_prefix('|')
        .unwrap_or(s.trim())
        .chars()
        .peekable();
    while let Some(c) = it.next() {
        match c {
            '|' => {
                r.push(b.trim().to_owned());
                b.clear()
            }
            '\\' if matches!(it.peek(), Some('|' | '\\')) => {
                b.push(it.next().expect("peeked escape character"))
            }
            _ => b.push(c),
        }
    }
    if !b.is_empty() {
        r.push(b.trim().into())
    }
    r
}
fn rows(s: &str, f: &str) -> Result<V> {
    let mut rows: Vec<Vec<String>> = vec![];
    if f == "csv" {
        let input = csv::normalize(s);
        let mut reader = csv::Reader::new(&input, ',');
        while let Some(row) = reader.row().map_err(err)? {
            if rows.len() >= 50001 || (rows.len() + 1) * row.len() > 250000 {
                return Err("table too large".into());
            }
            rows.push(row)
        }
    } else {
        let sep = regex::Regex::new("^:?-+:?$").expect("valid static regex");
        for (i, line) in s.trim().split('\n').enumerate() {
            let r = cells(line);
            if i == 1 {
                if r.len() != rows[0].len() {
                    return Err("invalid table delimiter".into());
                }
                if r.iter().any(|c| !sep.is_match(c)) {
                    return Err("expected Markdown separator".into());
                }
            } else {
                rows.push(r)
            }
        }
    }
    if rows.len() < 2 || rows[0].is_empty() {
        return Err("expected header and data rows".into());
    }
    let head = &rows[0];
    if rows.len() > 50001 || head.len() > 2048 || rows.len() * head.len() > 250000 {
        return Err("table too large".into());
    }
    if head.iter().any(|k| k.len() > 1024) {
        return Err("column name too long".into());
    }
    if head.iter().map(String::len).sum::<usize>() * (rows.len() - 1) > 16 << 20 {
        return Err(LARGE.into());
    }
    if head.iter().any(String::is_empty) || head.iter().collect::<HashSet<_>>().len() != head.len()
    {
        return Err("empty or duplicate column".into());
    }
    let mut out = vec![];
    for (i, r) in rows[1..].iter().enumerate() {
        if r.len() != head.len() {
            return Err(format!("row {} has wrong width", i + 2));
        }
        out.push(V::Object(
            head.iter()
                .cloned()
                .zip(r.iter().cloned().map(V::String))
                .collect(),
        ))
    }
    Ok(V::Array(out))
}
fn scalar(v: &V) -> Result<String> {
    match v {
        V::String(s) => Ok(s.clone()),
        V::Array(_) | V::Object(_) => Err("nested values require JSON, YAML or TOML".into()),
        _ => Ok(literal(v)),
    }
}
fn table(b: &mut String, v: &V, f: &str) -> Result<()> {
    let a = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
    let first = a
        .first()
        .ok_or("empty table")?
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("expected nonempty row maps")?;
    if a.len() > 50000
        || first.len() > 2048
        || a.len().saturating_add(1).saturating_mul(first.len()) > 250000
        || first.keys().any(|k| k.len() > 1024)
    {
        return Err("table too large or column name too long".into());
    }
    if first.contains_key("") {
        return Err("empty column".into());
    }
    let write = |b: &mut String, r: Vec<String>| -> Result<()> {
        if f == "csv" {
            csv::write_row(b, &r);
            return Ok(());
        } else {
            b.push('|');
            for c in r {
                if c.contains(['\n', '\r']) {
                    return Err("multiline Markdown cell".into());
                }
                *b += &format!(" {} |", c.replace('\\', "\\\\").replace('|', "\\|"))
            }
        }
        b.push('\n');
        Ok(())
    };
    write(b, first.keys().cloned().collect())?;
    if f == "markdown" {
        *b += &format!("|{}\n", " --- |".repeat(first.len()))
    }
    for row in a {
        let m = row
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or("expected nonempty row maps")?;
        if m.keys().ne(first.keys()) {
            return Err("inconsistent columns".into());
        }
        write(b, m.values().map(scalar).collect::<Result<_>>()?)?
    }
    Ok(())
}
fn key(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn toml(v: &V) -> bool {
    match v {
        V::Null | V::Object(_) => false,
        V::Array(a) => a.iter().all(toml),
        _ => true,
    }
}
fn assign(s: &str, f: &str) -> Result<V> {
    let mut root = json!({});
    let mut m = &mut root;
    let mut seen = HashSet::new();
    for (i, l) in s.lines().map(str::trim).enumerate() {
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let bad = || {
            format!(
                "line {}: unsupported {f} assignment or duplicate key",
                i + 1
            )
        };
        if f == "toml" && l.starts_with('[') && l.ends_with(']') {
            let path = &l[1..l.len() - 1];
            if path.matches('.').count() >= 64 {
                return Err(LARGE.into());
            }
            if !seen.insert(path) {
                return Err(bad());
            }
            m = &mut root;
            for k in path.split('.') {
                if !key(k) {
                    return Err(bad());
                }
                if m.get(k).is_none() {
                    m[k] = json!({})
                }
                m = &mut m[k];
                if !m.is_object() {
                    return Err(bad());
                }
            }
            continue;
        }
        let (k, a) = l.split_once('=').ok_or_else(bad)?;
        let (k, a) = (k.trim(), a.trim());
        if !key(k) || m.get(k).is_some() {
            return Err(bad());
        }
        m[k] = if f == "env" {
            if k.contains('-') {
                return Err(bad());
            }
            if let Some(s) = a.strip_prefix('\'') {
                s.strip_suffix('\'').ok_or_else(bad)?.into()
            } else if a.starts_with('"') {
                V::String(serde_json::from_str(a).map_err(|_| bad())?)
            } else {
                a.into()
            }
        } else {
            if !json_depth_ok(a) {
                return Err(LARGE.into());
            }
            let x = serde_json::from_str(a).map_err(|_| bad())?;
            if !toml(&x) || a.contains("\\/") {
                return Err(bad());
            }
            x
        }
    }
    Ok(root)
}
fn write_map(b: &mut String, m: &Map<String, V>, f: &str, path: &str) -> Result<()> {
    for (k, v) in m {
        if !key(k) {
            return Err(format!("unsupported key {k:?}"));
        }
        if f == "env" {
            let s = scalar(v)?;
            if k.contains('-') {
                return Err("invalid env key".into());
            }
            *b += &format!("{k}={}\n", literal(&V::String(s)))
        } else if !v.is_object() {
            if !toml(v) {
                return Err("TOML cannot encode null or arrays of maps".into());
            }
            *b += &format!("{k} = {}\n", literal(v))
        }
    }
    for (k, v) in m {
        if let Some(child) = v.as_object() {
            if b.len() + path.len() > 32 << 20 {
                return Err(LARGE.into());
            }
            *b += &format!("[{path}{k}]\n");
            write_map(b, child, f, &format!("{path}{k}."))?
        }
    }
    Ok(())
}
fn list(s: &str) -> bool {
    s == "-" || s.starts_with("- ")
}
fn pair(s: &str) -> Option<(&str, &str)> {
    let (k, v) = s.split_once(':')?;
    (key(k) && (v.is_empty() || v.starts_with(' '))).then(|| (k, v.trim()))
}
fn yaml_scalar(s: &str) -> Result<V> {
    if s.starts_with(['[', '{']) && !json_depth_ok(s) {
        return Err(LARGE.into());
    }
    if let Ok(v) = serde_json::from_str(s) {
        return Ok(v);
    }
    if let Some(a) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        return Ok(a.replace("''", "'").into());
    }
    if s.starts_with(|c| "!&*|>{}[]\"'#%@`?,".contains(c))
        || s.contains(": ")
        || s.contains(" #")
        || matches!(s, "---" | "...")
        || list(s)
    {
        return Err("unsupported YAML scalar, use a JSON-quoted string".into());
    }
    Ok(s.into())
}
const BAD: &str = "unsupported YAML syntax, duplicate key or inconsistent indentation";
fn yaml(s: &str) -> Result<V> {
    let mut lines = vec![];
    for l in s.lines() {
        let mut t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if l.contains('\t') {
            return Err("YAML tabs unsupported".into());
        }
        let mut n = l.len() - l.trim_start_matches(' ').len();
        if list(t) {
            let a = t[1..].trim();
            if pair(a).is_some() {
                lines.push((n, "-"));
                n += t.len() - a.len();
                t = a
            }
        }
        lines.push((n, t))
    }
    if lines.first().is_none_or(|x| x.0 != 0) {
        return Err(BAD.into());
    }
    let mut i = 0;
    let v = block(&lines, &mut i, 0)?;
    if i != lines.len() {
        return Err(BAD.into());
    }
    Ok(v)
}
fn block(lines: &[(usize, &str)], i: &mut usize, d: usize) -> Result<V> {
    if d > 64 {
        return Err(LARGE.into());
    }
    let (n, t) = lines[*i];
    let array = list(t);
    let mut a = vec![];
    let mut m = Map::new();
    while *i < lines.len() && lines[*i].0 == n {
        let t = lines[*i].1;
        *i += 1;
        let (k, s) = if array {
            if !list(t) {
                return Err(BAD.into());
            }
            ("", t[1..].trim())
        } else if let Some((k, s)) = pair(t) {
            if m.contains_key(k) {
                return Err(BAD.into());
            }
            (k, s)
        } else if m.is_empty() {
            return yaml_scalar(t);
        } else {
            return Err(BAD.into());
        };
        let x = if s.is_empty() {
            if lines.get(*i).is_none_or(|l| l.0 <= n) {
                return Err(BAD.into());
            }
            block(lines, i, d + 1)?
        } else {
            yaml_scalar(s)?
        };
        if array {
            a.push(x)
        } else {
            m.insert(k.to_owned(), x);
        }
    }
    Ok(if array { V::Array(a) } else { V::Object(m) })
}
fn nested(v: &V) -> bool {
    matches!(v,V::Object(m) if !m.is_empty()) || matches!(v,V::Array(a) if !a.is_empty())
}
fn write_yaml(b: &mut String, v: &V, p: &str) -> Result<()> {
    let mut item = |k: &str, x: &V| -> Result<()> {
        *b += p;
        *b += k;
        if nested(x) {
            b.push('\n');
            write_yaml(b, x, &format!("{p}  "))?
        } else {
            *b += &format!(" {}\n", literal(x))
        }
        Ok(())
    };
    match v {
        V::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                if !key(k) {
                    return Err(format!("unsupported YAML key {k:?}"));
                }
                item(&format!("{k}:"), x)?
            }
        }
        V::Array(a) if !a.is_empty() => {
            for x in a {
                item("-", x)?
            }
        }
        _ => *b += &format!("{}\n", literal(v)),
    }
    Ok(())
}
