use super::*;
#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Document {
    pub input: String,
    pub mode: String,
    pub page_size: String,
    pub margin_pt: i64,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            input: String::new(),
            mode: String::new(),
            page_size: String::new(),
            margin_pt: 48,
        }
    }
}
fn wrap(s: &[u8], font: i32, size: i32, width: i32) -> usize {
    let (mut used, mut last) = (0, 0);
    for (i, &b) in s.iter().enumerate() {
        let n = match b {
            _ if font == 3 => 600,
            b' ' => 278,
            b'm' | b'w' | b'M' | b'W' => 1000,
            b'a'..=b'z' | b'0'..=b'9' => 620,
            b'A'..=b'Z' => 800,
            _ => 1000,
        };
        used += n * size;
        if used > width * 1000 {
            return if last > 0 && font != 3 { last } else { i };
        }
        if b == 32 {
            last = i + 1
        }
    }
    s.len()
}
pub fn text_pdf(q: Document) -> Result<Vec<u8>> {
    if q.input.len() > 1 << 20
        || q.input.trim().is_empty()
        || !(0..=144).contains(&q.margin_pt)
        || !matches!(q.page_size.as_str(), "" | "a4" | "letter")
        || !matches!(q.mode.as_str(), "" | "markdown" | "text")
    {
        return Err("check text (1 MiB max), mode, page and margins".into());
    }
    let margin = q.margin_pt as i32;
    let (w, h) = if q.page_size == "letter" { LETTER } else { A4 };
    let (width, height) = (w.round() as i32, h.round() as i32);
    let mut pages = vec![vec![]];
    let mut y = height - margin;
    let mut code = false;
    let list = regex::bytes::Regex::new(r"^([-+*]|[0-9]{1,8}[.)]) +").expect("valid static regex");
    for raw in q.input.split('\n') {
        let mut buf = vec![];
        for c in raw.strip_suffix('\r').unwrap_or(raw).chars() {
            match c {
                '\t' => buf.extend(b"    "),
                ' '..='~' | '\u{a0}'..='ÿ' => buf.push(c as u8),
                '—' | '–' => buf.push(b'-'),
                '’' => buf.push(39),
                _ => buf.push(b'?'),
            }
        }
        let (mut font, mut size, mut indent) = (1, 11, 0);
        let mut rule = false;
        let mut line = &mut buf[..];
        if q.mode != "text" {
            if line.trim_ascii().starts_with(b"```") {
                code = !code;
                continue;
            }
            if code {
                font = 3;
                size = 10
            } else if matches!(&*line, b"---" | b"***" | b"___") {
                rule = true
            } else if list.is_match(line) {
                indent = 14;
                if b"*+-".contains(&line[0]) {
                    line[0] = 149
                }
            } else {
                let n = line.iter().take_while(|&&c| c == 35).count();
                if (1..=3).contains(&n) && line.get(n) == Some(&32) {
                    font = 2;
                    size = 26 - n as i32 * 4;
                    line = &mut line[n + 1..]
                }
            }
        }
        loop {
            if y - size < 38.max(margin) {
                if pages.len() >= 500 {
                    return Err("document exceeds 500 pages".into());
                }
                pages.push(vec![]);
                y = height - margin
            }
            y -= size;
            let p = pages.last_mut().expect("at least one page was created");
            let x = margin + indent;
            let n = wrap(line, font, size, width - margin - x);
            if rule {
                writeln!(p, "{x} {y} m {} {y} l S", width - margin)
                    .expect("writing to memory cannot fail")
            } else if n > 0 {
                write!(p, "BT /F{font} {size} Tf {x} {y} Td (")
                    .expect("writing to memory cannot fail");
                for &b in &line[..n] {
                    if matches!(b, 40 | 41 | 92) {
                        p.push(92)
                    }
                    p.push(b)
                }
                p.extend(b") Tj ET\n")
            }
            y -= 5;
            line = &mut line[n..];
            if line.is_empty() {
                break;
            }
            if indent != 0 {
                indent = 28
            }
        }
    }
    let n = pages.len();
    let mut w = Writer::new(6, n);
    for (i, f) in ["Helvetica", "Helvetica-Bold", "Courier"]
        .iter()
        .enumerate()
    {
        w.obj(i + 3);
        writeln!(
            w.buf,
            "<< /Type /Font /Subtype /Type1 /BaseFont /{f} /Encoding /WinAnsiEncoding >>\nendobj"
        )
        .expect("writing to memory cannot fail")
    }
    for (i, mut p) in pages.into_iter().enumerate() {
        writeln!(
            p,
            "BT /F1 9 Tf {} 19 Td (Page {} / {n}) Tj ET",
            width / 2 - 22,
            i + 1
        )
        .expect("writing to memory cannot fail");
        let id = w.stream("", &p);
        w.obj(i + 6);
        writeln!(w.buf,"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {id} 0 R >>\nendobj").expect("writing to memory cannot fail")
    }
    Ok(w.finish())
}
