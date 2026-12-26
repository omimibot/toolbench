use super::*;
use quick_xml::{escape::unescape, events::Event, Reader};
use std::sync::LazyLock;
const MAX_DEPTH: usize = 256;
fn valid_name(name: &str) -> bool {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[\pL_:][\pL\pN\pM_:.-]*$").expect("valid static regex"));
    NAME.is_match(name) && name.matches(':').count() <= 1
}

fn line_number(prefix: &str) -> usize {
    prefix.bytes().filter(|&c| c == 10).count() + 1
}

struct Piece<'a> {
    raw: &'a str,
    depth: usize,
    parent: Option<usize>,
    space: bool,
    mixed: bool,
}

pub(super) fn xml(q: &Query) -> Result<Value> {
    let mode = q.s("mode");
    ensure!(
        matches!(mode, "" | "validate" | "format" | "minify"),
        "unknown XML mode"
    );
    let s = q
        .s("input")
        .strip_prefix('\u{feff}')
        .unwrap_or(q.s("input"));
    ensure!(s.len() <= 512 << 10, "XML exceeds 512 KiB");
    let mut r = quick_xml::NsReader::from_str(s);
    r.config_mut().expand_empty_elements = true;
    let mut stack: Vec<usize> = vec![];
    let mut parts: Vec<Piece> = vec![];
    let (mut elements, mut attributes, mut doctype) = (0, 0, false);
    loop {
        let start = r.buffer_position() as usize;
        let token = r.read_event();
        let end = s.floor_char_boundary(r.buffer_position() as usize);
        let invalid_at = |offset: usize, msg: String, elements, attributes| {
            let prefix = &s[..s.floor_char_boundary(offset)];
            let column = prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count()
                + 1;
            Ok(json!({
                "valid":false,"elements":elements,"attributes":attributes,
                "line":line_number(prefix),"column":column,"error":msg
            }))
        };
        macro_rules! invalid {
            ($msg:expr) => {
                return invalid_at(end, $msg.to_string(), elements, attributes)
            };
        }
        let mut p = Piece {
            raw: &s[start..end],
            depth: stack.len(),
            parent: stack.last().copied(),
            space: false,
            mixed: false,
        };
        match token {
            Err(e) => {
                if s[start..].starts_with("<!") && !s[start..].starts_with("<!--") {
                    if let Some(n) = s[start..].find('>') {
                        return invalid_at(
                            start + n + 1,
                            "invalid XML directive".into(),
                            elements,
                            attributes,
                        );
                    }
                }
                let line = line_number(&s[..end]);
                if let quick_xml::Error::IllFormed(
                    quick_xml::errors::IllFormedError::MismatchedEndTag { expected, found },
                ) = e
                {
                    invalid!(format!("XML syntax error on line {line}: element <{expected}> closed by </{found}>"))
                }
                invalid!(format!("XML syntax error on line {line}: {e}"))
            }
            Ok(Event::Eof) => {
                if !stack.is_empty() {
                    invalid!(format!(
                        "XML syntax error on line {}: unexpected EOF",
                        line_number(s)
                    ))
                }
                if elements == 0 {
                    invalid!("missing root element")
                }
                break;
            }
            Ok(Event::Start(t)) => {
                let name = t.name();
                let name = std::str::from_utf8(name.as_ref())?;
                if !valid_name(name) {
                    let offset = start + 1 + name.len();
                    return invalid_at(
                        offset,
                        format!(
                            "XML syntax error on line {}: invalid XML name: {name}",
                            line_number(&s[..offset])
                        ),
                        elements,
                        attributes,
                    );
                }
                if stack.is_empty() && elements > 0 {
                    invalid!("multiple root elements")
                }
                ensure!(p.depth < MAX_DEPTH, "XML exceeds {MAX_DEPTH} levels");
                let mut seen = HashSet::new();
                let mut duplicate = None;
                let mut n = 0;
                for a in t.attributes().with_checks(false) {
                    let a = match a {
                        Ok(a) => a,
                        Err(quick_xml::events::attributes::AttrError::ExpectedEq(at)) => {
                            let end = s.floor_char_boundary(start + 1 + at);
                            let attr = s[start..end]
                                .split_whitespace()
                                .next_back()
                                .unwrap_or_default();
                            let pos = end - attr.len();
                            let (pos, msg) = if valid_name(attr) {
                                (end, "attribute name without = in element")
                            } else {
                                (pos, "expected attribute name in element")
                            };
                            return invalid_at(
                                pos,
                                format!(
                                    "XML syntax error on line {}: {msg}",
                                    line_number(&s[..pos])
                                ),
                                elements,
                                attributes,
                            );
                        }
                        Err(e) => invalid!(e),
                    };
                    let raw = std::str::from_utf8(a.key.as_ref())?;
                    if !valid_name(raw) {
                        invalid!(format!(
                            "XML syntax error on line {}: invalid XML name: {raw}",
                            line_number(&s[..end])
                        ))
                    }
                    let key = r.resolver().resolve_attribute(a.key);
                    if !seen.insert(key) {
                        duplicate =
                            Some(String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned())
                    }
                    let v = match a.unescape_value() {
                        Ok(x) => x,
                        Err(e) => invalid!(e),
                    };
                    if a.key.as_ref() == b"xml:space" && v == "preserve" {
                        p.mixed = true
                    }
                    n += 1
                }
                elements += 1;
                attributes += n;
                if let Some(k) = duplicate {
                    invalid!(format!("duplicate attribute {k}"))
                }
                stack.push(parts.len());
            }
            Ok(Event::End(_)) => {
                let Some(parent) = stack.pop() else {
                    invalid!("unexpected closing tag")
                };
                p.depth -= 1;
                if parts.len() == parent + 1 || parts.len() == parent + 2 && parts[parent + 1].space
                {
                    parts[parent].mixed = true
                }
                if p.raw.is_empty() {
                    continue;
                }
            }
            Ok(Event::Text(_) | Event::CData(_) | Event::GeneralRef(_)) => {
                if p.raw.starts_with('&') && unescape(p.raw).is_err() {
                    invalid!(format!(
                        "XML syntax error on line {}: invalid character entity {}",
                        line_number(&s[..end]),
                        p.raw
                    ))
                }
                p.space = p.raw.trim_matches([' ', '\n', '\r', '\t']).is_empty();
                if !p.space {
                    if let Some(i) = p.parent {
                        parts[i].mixed = true
                    } else {
                        invalid!("text outside root element")
                    }
                }
            }
            Ok(Event::Decl(_)) if start != 0 => invalid!("misplaced XML declaration"),
            Ok(Event::PI(t)) if t.target().eq_ignore_ascii_case(b"xml") => {
                invalid!("misplaced XML declaration")
            }
            Ok(Event::DocType(_)) => {
                if doctype || elements != 0 || !p.raw.starts_with("<!DOCTYPE ") {
                    invalid!("invalid XML directive")
                }
                doctype = true
            }
            _ => (),
        }
        parts.push(p)
    }
    let mut out = String::new();
    if mode == "validate" {
        out += "Valid XML"
    } else {
        for i in 0..parts.len() {
            let mixed = parts[i].parent.is_some_and(|j| parts[j].mixed);
            let p = &mut parts[i];
            if mixed {
                p.mixed = true
            } else {
                if p.space {
                    continue;
                }
                if mode != "minify" && !out.is_empty() {
                    ensure!(
                        out.len() + 2 * p.depth <= 4 << 20,
                        "formatted XML exceeds 4 MiB"
                    );
                    out.push('\n');
                    out += &"  ".repeat(p.depth)
                }
            }
            ensure!(
                out.len() + p.raw.len() <= 4 << 20,
                "formatted XML exceeds 4 MiB"
            );
            out += p.raw
        }
    }
    Ok(json!({"valid":true,"elements":elements,"attributes":attributes,"output":out}))
}

fn round_svg(s: &str, p: usize) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?")
            .expect("valid static regex")
    });
    let mut out = String::new();
    let mut last = 0;
    for m in NUMBER.find_iter(s) {
        out += &s[last..m.start()];
        if last != 0 && m.start() == last {
            out.push(' ')
        }
        last = m.end();
        let n = m.as_str();
        if n.contains('.') && !n.contains(['e', 'E']) {
            if let Some(v) = n.parse::<f64>().ok().filter(|v| v.is_finite()) {
                let t = format!("{v:.p$}");
                let t = if p == 0 {
                    &t
                } else {
                    t.trim_end_matches('0').trim_end_matches('.')
                };
                out += if t == "-0" { "0" } else { t };
                continue;
            }
        }
        out += n
    }
    out + &s[last..]
}

#[derive(Default)]
struct Frame {
    skip: bool,
    text: bool,
    prune: bool,
    start: usize,
    content: usize,
}

fn split_name(s: &str) -> (&str, &str) {
    s.split_once(':').unwrap_or(("", s))
}

fn editor(s: &str) -> bool {
    matches!(s, "inkscape" | "sodipodi")
}

pub(super) fn svg(q: &Query) -> Result<Value> {
    let s = q.s("input");
    let prec = q.0["precision"].as_i64();
    ensure!(
        prec.is_none_or(|p| (0..=8).contains(&p)),
        "precision must be 0–8"
    );
    let mut r = Reader::from_str(s);
    r.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Frame> = vec![];
    let mut seen = false;
    let mut out = String::new();
    let mut warnings = vec![];
    let mut warn = |s: String| {
        if warnings.len() < 100 {
            warnings.push(s)
        }
    };
    let bad = "invalid SVG document";
    loop {
        let pos = r.buffer_position() as usize;
        let ev = r.read_event().map_err(|_| anyhow!(bad))?;
        let parent = stack.last();
        match ev {
            Event::Eof => break,
            Event::Start(t) => {
                ensure!(stack.len() < MAX_DEPTH, "SVG exceeds {MAX_DEPTH} levels");
                let name = t.name();
                let name = std::str::from_utf8(name.as_ref())?;
                ensure!(
                    valid_name(name),
                    "XML syntax error on line {}: invalid XML name: {name}",
                    line_number(&s[..pos])
                );
                let (prefix, local) = split_name(name);
                let n = local.to_lowercase();
                if parent.is_none() {
                    ensure!(!seen && n == "svg", bad);
                    seen = true
                }
                let dangerous = matches!(n.as_str(), "script" | "foreignobject");
                if dangerous {
                    warn(format!("Removed <{local}>"))
                }
                let mut f = Frame {
                    skip: parent.is_some_and(|x| x.skip)
                        || dangerous
                        || editor(prefix)
                        || n == "metadata",
                    text: parent.is_some_and(|x| x.text)
                        || matches!(n.as_str(), "text" | "tspan" | "style" | "title" | "desc"),
                    start: out.len(),
                    ..Default::default()
                };
                if !f.skip {
                    out.push('<');
                    out += name
                }
                let mut attrs = 0;
                for a in t.attributes().with_checks(false) {
                    let a = a?;
                    let key = std::str::from_utf8(a.key.as_ref())?;
                    ensure!(valid_name(key), bad);
                    let (ns, k) = split_name(key);
                    let k = k.to_lowercase();
                    let mut v = a.unescape_value()?.into_owned();
                    if k.starts_with("on") {
                        warn(format!("Removed event attribute {k}"));
                        continue;
                    }
                    if k == "href"
                        && v.split_whitespace()
                            .collect::<String>()
                            .to_lowercase()
                            .starts_with("javascript:")
                    {
                        warn("Removed javascript: href".into());
                        continue;
                    }
                    if f.skip || editor(ns) || ns == "xmlns" && editor(&k) {
                        continue;
                    }
                    if ns == "xml" && k == "space" && v == "preserve" {
                        f.text = true
                    }
                    if let Some(p) = prec {
                        if ns.is_empty()
                            && matches!(
                                k.as_str(),
                                "d" | "x"
                                    | "y"
                                    | "width"
                                    | "height"
                                    | "rx"
                                    | "ry"
                                    | "cx"
                                    | "cy"
                                    | "r"
                                    | "x1"
                                    | "x2"
                                    | "y1"
                                    | "y2"
                                    | "points"
                                    | "viewbox"
                                    | "transform"
                                    | "stroke-width"
                            )
                        {
                            v = round_svg(&v, p as usize)
                        }
                    }
                    let value = html(&v)
                        .replace('\n', "&#xA;")
                        .replace('\r', "&#xD;")
                        .replace('\t', "&#x9;");
                    out += &format!(" {key}=\"{value}\"");
                    attrs += 1
                }
                if !f.skip {
                    out.push('>');
                    f.content = out.len();
                    f.prune = attrs == 0 && matches!(n.as_str(), "defs" | "g")
                }
                stack.push(f)
            }
            Event::End(t) => {
                let f = stack.pop().ok_or_else(|| anyhow!(bad))?;
                if !f.skip {
                    if f.content == out.len() {
                        if f.prune {
                            out.truncate(f.start)
                        } else {
                            out.pop();
                            out += "/>"
                        }
                    } else {
                        out += "</";
                        out += std::str::from_utf8(t.name().as_ref())?;
                        out.push('>')
                    }
                }
            }
            Event::DocType(_) => bail!("SVG directives are unsupported"),
            Event::Text(_) | Event::CData(_) | Event::GeneralRef(_) => {
                let raw = &s[pos..r.buffer_position() as usize];
                let text = if let Event::CData(t) = ev {
                    t.xml10_content()?.into_owned()
                } else {
                    unescape(raw)
                        .map_err(|_| {
                            anyhow!(
                                "XML syntax error on line {}: invalid character entity {raw}",
                                line_number(&s[..pos])
                            )
                        })?
                        .into_owned()
                };
                if parent.is_some_and(|f| f.skip)
                    || !parent.is_some_and(|f| f.text) && text.trim().is_empty()
                {
                    continue;
                }
                ensure!(parent.is_some(), bad);
                out += &html(&text).replace('\r', "&#xD;").replace('\t', "&#x9;");
            }
            _ => (),
        }
    }
    ensure!(seen && stack.is_empty(), bad);
    Ok(json!({
        "output": out,
        "findings": warnings,
        "original_bytes": s.len(),
        "optimized_bytes": out.len(),
        "saved_percent": 100.*(s.len() as f64-out.len() as f64)/s.len() as f64
    }))
}

#[test]
fn preserve_and_clean() {
    let s = "<a xml:space=\"preserve\"> <b/> </a>";
    assert_eq!(
        xml(&Query(json!({"input":s}))).expect("preserve and clean fixture")["output"],
        s
    );
    assert_eq!(round_svg("M1.23.45L8.14-0.03", 1), "M1.2 0.5L8.1 0");
    let v=svg(&Query(json!({"input":r#"<svg onload="x"><script>x</script><g><defs/></g><rect href="Java&#x9;Script:x"/></svg>"#}))).expect("preserve and clean fixture");
    assert_eq!(v["output"], "<svg><rect/></svg>");
}
