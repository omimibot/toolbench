use super::*;
use std::sync::LazyLock;
fn inline(s: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"`[^`]+`|\[[^\]]+\]\([^\s)]+\)|\*\*[^*]+\*\*|__[^_]+__|\*[^*]+\*|_[^_]+_")
            .expect("valid static regex")
    });
    let mut out = String::new();
    let mut last = 0;
    for m in RE.find_iter(s) {
        out += &html(&s[last..m.start()]);
        last = m.end();
        let v = m.as_str();
        if v.starts_with('[') {
            let (label, link) = v[1..v.len() - 1]
                .split_once("](")
                .expect("link pattern includes the delimiter");
            if !link.contains(['\\', '"', '\'', '<', '>'])
                && !link.chars().any(char::is_control)
                && link.split_once("://").is_some_and(|(s, h)| {
                    (s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
                        && !h.starts_with('/')
                })
                && url::Url::parse(link).is_ok_and(|u| u.has_host())
            {
                out += &format!(
                    "<a href=\"{}\" rel=\"noopener noreferrer\">{}</a>",
                    html(link),
                    html(label)
                )
            } else {
                out += &html(label)
            }
        } else {
            let (tag, n) = if v.starts_with('`') {
                ("code", 1)
            } else if v.as_bytes()[0] == v.as_bytes()[1] {
                ("strong", 2)
            } else {
                ("em", 1)
            };
            out += &format!("<{tag}>{}</{tag}>", html(&v[n..v.len() - n]))
        }
    }
    out + &html(&s[last..])
}

fn row(out: &mut String, s: &str, tag: &str) {
    out.push_str("<tr>");
    for c in s.trim().trim_matches('|').split('|') {
        out.push_str(&format!("<{tag}>{}</{tag}>", inline(c.trim())))
    }
    out.push_str("</tr>")
}

pub(super) fn markdown(q: &Query) -> Result<Value> {
    let block = Regex::new(r"^(#{1,6} |[-*+] |[0-9]+\. |>|---+$|\*\*\*+$|___+$)")?;
    let divider = Regex::new(r"^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?$")?;
    let input = q.s("input").replace("\r\n", "\n");
    let mut lines = input.split('\n').peekable();
    let mut out = String::new();
    let mut active = "";
    let fence = "```";
    while let Some(line) = lines.next() {
        let s = line.trim();
        let prefix = block.find(s).map_or("", |m| m.as_str());
        let table = s.contains('|') && lines.peek().is_some_and(|l| divider.is_match(l.trim()));
        let tag = if s.is_empty()
            || s.starts_with(fence)
            || table
            || prefix.starts_with('#')
            || s == prefix && prefix != ">"
        {
            ""
        } else if prefix.is_empty() {
            "p"
        } else if prefix == ">" {
            "blockquote"
        } else if prefix.starts_with(['-', '*', '+']) {
            "ul"
        } else {
            "ol"
        };
        if active != tag {
            if !active.is_empty() {
                out += &format!("</{active}>")
            }
            if !tag.is_empty() {
                out += &format!("<{tag}>")
            }
            active = tag
        } else if tag == "p" {
            out.push(' ')
        }
        if s.is_empty() {
            continue;
        }
        if s.starts_with(fence) {
            out += "<pre><code>";
            for l in lines.by_ref() {
                if l.trim().starts_with(fence) {
                    break;
                }
                out += &html(l);
                out.push('\n')
            }
            out += "</code></pre>"
        } else if table {
            out += "<table>";
            row(&mut out, s, "th");
            lines.next();
            while let Some(l) = lines.next_if(|l| l.contains('|')) {
                row(&mut out, l, "td")
            }
            out += "</table>"
        } else if prefix.is_empty() {
            out += &inline(s)
        } else if prefix.starts_with('#') {
            let n = prefix.len() - 1;
            out += &format!("<h{n}>{}</h{n}>", inline(&s[n + 1..]))
        } else if prefix == ">" {
            out += &inline(s[1..].trim());
            out.push('\n')
        } else if prefix == s {
            out += "<hr>"
        } else {
            out += &format!("<li>{}</li>", inline(&s[prefix.len()..]))
        }
    }
    if !active.is_empty() {
        out += &format!("</{active}>")
    }
    // Preserve escaped HTML as visible text without emitting literal event
    // assignments, even when the input was inside a code fence.
    static HANDLER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(\bon[a-z]+\s*)=").expect("event attribute pattern"));
    Ok(json!({"html":HANDLER.replace_all(&out, "${1}&#61;")}))
}

pub(super) fn text(q: &Query) -> Result<Value> {
    let s = q.s("input");
    let mode = q.s("mode");
    let mut lines = s.lines().collect::<Vec<_>>();
    let mut out = json!({"words":s.split_whitespace().count(),"characters":s.chars().count(),"bytes":s.len(),"lines":lines.len()});
    let output = match mode {
        "" | "stats" => s.to_owned(),
        "upper" => s.to_uppercase(),
        "lower" => s.to_lowercase(),
        "sort" | "unique" | "reverse" | "trim" => {
            match mode {
                "sort" => lines.sort(),
                "unique" => {
                    let mut seen = HashSet::new();
                    lines.retain(|v| seen.insert(*v))
                }
                "reverse" => lines.reverse(),
                _ => {
                    for l in &mut lines {
                        *l = l.trim()
                    }
                }
            }
            lines.join("\n")
        }
        "base" => {
            let base = q.n("base");
            ensure!(matches!(base, 2 | 8 | 10 | 16), "invalid base");
            let s = s.trim();
            ensure!(s.len() <= 4096, "number too long");
            let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
            let n = rsa::BigUint::parse_bytes(digits.as_bytes(), base as u32)
                .filter(|_| !digits.contains(['_', '+']))
                .ok_or_else(|| anyhow!("invalid integer for selected base"))?;
            let sign = if s.starts_with('-') && n.bits() != 0 {
                "-"
            } else {
                ""
            };
            let mut result = vec![];
            for (k, b) in [("binary", 2), ("octal", 8), ("decimal", 10), ("hex", 16)] {
                let v = format!("{sign}{}", n.to_str_radix(b));
                out[k] = json!(v);
                result.push(v)
            }
            format!(
                "Binary   {}\nOctal    {}\nDecimal  {}\nHex      {}",
                result[0], result[1], result[2], result[3]
            )
        }
        "camel" | "pascal" | "snake" | "screaming" | "kebab" | "title" => {
            let s = Regex::new(r"(\p{Lu})(\p{Lu}\p{Ll})")?.replace_all(s, "$1 $2");
            let s = Regex::new(r"([\p{Ll}0-9])(\p{Lu})")?
                .replace_all(&s, "$1 $2")
                .to_lowercase();
            let sep = match mode {
                "snake" | "screaming" => "_",
                "kebab" => "-",
                "title" => " ",
                _ => "",
            };
            static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"[^\p{Alphabetic}\p{N}\p{M}]+").expect("Unicode word separators")
            });
            let words = SEPARATORS
                .split(&s)
                .filter(|s| !s.is_empty())
                .enumerate()
                .map(|(i, w)| {
                    if matches!(mode, "pascal" | "title") || mode == "camel" && i > 0 {
                        let mut it = w.chars();
                        it.next()
                            .expect("empty words were filtered out")
                            .to_uppercase()
                            .to_string()
                            + it.as_str()
                    } else {
                        w.into()
                    }
                })
                .collect::<Vec<String>>()
                .join(sep);
            if mode == "screaming" {
                words.to_uppercase()
            } else {
                words
            }
        }
        _ => bail!("unknown transform"),
    };
    out["output"] = json!(output);
    Ok(out)
}

#[test]
fn markdown_safety() {
    let v=markdown(&Query(json!({"input":"# A\n<script> [x](javascript:alert) [ok](https://example.org)\n|a|b|\n|---|---|\n|1|2|"}))).expect("markdown safety fixture");
    let s = v["html"].as_str().expect("expected string");
    assert!(
        !s.contains("<script")
            && !s.contains("javascript:")
            && s.contains("<table>")
            && s.contains("noopener")
    );
    assert_eq!(
        text(&Query(json!({"mode":"camel","input":"HTTPServer"})))
            .expect("markdown safety fixture")["output"],
        "httpServer"
    );
}
