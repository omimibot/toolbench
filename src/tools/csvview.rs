use super::*;
use std::cmp::Ordering;
// The csv crate accepts bare quotes. Require quoted fields to close before
// a delimiter or end of record, including during delimiter detection.
struct Reader<'a> {
    s: &'a str,
    delim: char,
    line: usize,
}

impl Reader<'_> {
    fn row(&mut self) -> Result<Option<Vec<String>>> {
        while let Some(rest) = self.s.strip_prefix('\n') {
            self.line += 1;
            self.s = rest
        }
        if self.s.is_empty() {
            return Ok(None);
        }
        let input = self.s;
        let start_line = self.line;
        let invalid = |offset: usize, quoted: bool| {
            let prefix = &input[..offset];
            let line = start_line + prefix.bytes().filter(|&b| b == 10).count();
            let column = prefix.rsplit('\n').next().unwrap_or_default().len() + 1;
            let msg = if quoted {
                "extraneous or missing \" in quoted-field"
            } else {
                "bare \" in non-quoted-field"
            };
            if line == start_line {
                anyhow!("parse error on line {line}, column {column}: {msg}")
            } else {
                anyhow!("record on line {start_line}; parse error on line {line}, column {column}: {msg}")
            }
        };
        let mut row = vec![];
        loop {
            let mut cell = String::new();
            if let Some(rest) = self.s.strip_prefix('"') {
                self.s = rest;
                loop {
                    let Some((v, rest)) = self.s.split_once('"') else {
                        return Err(invalid(input.len(), true));
                    };
                    self.line += v.bytes().filter(|&b| b == 10).count();
                    cell += v;
                    if let Some(rest) = rest.strip_prefix('"') {
                        cell.push('"');
                        self.s = rest;
                        continue;
                    }
                    ensure!(
                        rest.is_empty() || rest.starts_with([self.delim, '\n']),
                        invalid(input.len() - rest.len() - 1, true)
                    );
                    self.s = rest;
                    break;
                }
            } else {
                let i = self.s.find([self.delim, '\n']).unwrap_or(self.s.len());
                let v = &self.s[..i];
                if let Some(i) = v.find('"') {
                    return Err(invalid(input.len() - self.s.len() + i, false));
                }
                cell += v;
                self.s = &self.s[i..]
            }
            row.push(cell);
            if let Some(rest) = self.s.strip_prefix(self.delim) {
                self.s = rest
            } else {
                if let Some(rest) = self.s.strip_prefix('\n') {
                    self.line += 1;
                    self.s = rest
                }
                return Ok(Some(row));
            }
        }
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

fn compare(a: &str, b: &str) -> Ordering {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y).expect("finite numbers are comparable"),
        (Some(_), _) => Ordering::Less,
        (_, Some(_)) => Ordering::Greater,
        _ => a.cmp(b),
    }
}

fn export(fmt: &str, h: &[String], rows: &[Vec<String>]) -> Result<String> {
    let mut out = String::new();
    match fmt {
        "json" => {
            out.push('[');
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    out += ",\n"
                }
                let obj: BTreeMap<_, _> = h.iter().zip(row).collect();
                out += &json_escape(serde_json::to_string(&obj)?);
                ensure!(out.len() <= 16 << 20, "JSON export exceeds 16 MiB")
            }
            out.push(']')
        }
        "csv" | "markdown" => {
            for (i, row) in std::iter::once(h)
                .chain(rows.iter().map(Vec::as_slice))
                .enumerate()
            {
                if fmt == "csv" {
                    for (j, s) in row.iter().enumerate() {
                        if j > 0 {
                            out.push(',')
                        }
                        if s.contains([',', '\n', '\r', '"'])
                            || s.starts_with(char::is_whitespace)
                            || s == "\\."
                        {
                            out.push('"');
                            out += &s.replace('"', "\"\"");
                            out.push('"')
                        } else {
                            out += s
                        }
                    }
                    out.push('\n')
                } else {
                    out += "| ";
                    out += &row
                        .iter()
                        .map(|s| {
                            s.replace('\\', "\\\\")
                                .replace('|', "\\|")
                                .replace('\n', "<br>")
                        })
                        .collect::<Vec<_>>()
                        .join(" | ");
                    out += " |\n";
                    if i == 0 {
                        out.push('|');
                        out += &" --- |".repeat(h.len());
                        out.push('\n')
                    }
                }
            }
        }
        _ => bail!("invalid export format"),
    }
    Ok(out)
}

pub(super) fn csv_explore(q: &Query) -> Result<Value> {
    let input = q
        .s("input")
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n");
    let reader = |delim| Reader {
        s: input.strip_suffix('\r').unwrap_or(&input),
        delim,
        line: 1,
    };
    let bad = "invalid delimiter or header";
    let delim = match q.s("delimiter") {
        "comma" | "," => ',',
        "tab" | "\t" => '\t',
        "pipe" | "|" => '|',
        "semicolon" | ";" => ';',
        "" | "auto" => {
            let mut best = 0;
            let mut pick = None;
            for d in [',', '\t', ';', '|'] {
                let mut r = reader(d);
                let Ok(Some(h)) = r.row() else { continue };
                let mut score = h.len();
                if score > 1 {
                    for _ in 0..8 {
                        if !matches!(r.row(),Ok(Some(x)) if x.len()==h.len()) {
                            break;
                        }
                        score += 257
                    }
                }
                if score > best {
                    pick = Some(d);
                    best = score
                }
            }
            pick.ok_or_else(|| anyhow!(bad))?
        }
        _ => bail!(bad),
    };
    let mut r = reader(delim);
    let h = r
        .row()
        .ok()
        .flatten()
        .filter(|h| h.len() <= 256)
        .ok_or_else(|| anyhow!("expected a header with 1–256 columns"))?;
    let mut seen = HashSet::new();
    ensure!(
        h.iter()
            .all(|k| !k.is_empty() && k.len() <= 256 && seen.insert(k)),
        "use unique, non-empty headers up to 256 bytes"
    );
    let col = |key: &str| -> Result<Option<usize>> {
        let k = q.s(key);
        let idx = h.iter().position(|x| x == k);
        ensure!(k.is_empty() || idx.is_some(), "unknown column");
        Ok(idx)
    };
    let (scope, sort) = (col("search_column")?, col("sort_column")?);
    ensure!(matches!(q.s("order"), "" | "asc" | "desc"), "invalid order");
    let needle = q.s("search").to_lowercase();
    let mut rows = vec![];
    let mut total = 0;
    while total < 5000 {
        let line = r.line;
        let Some(row) = r.row()? else { break };
        ensure!(
            row.len() == h.len(),
            "record on line {line}: wrong number of fields"
        );
        total += 1;
        if row.iter().enumerate().any(|(i, s)| {
            scope.is_none_or(|x| x == i)
                && (needle.is_empty() || s.to_lowercase().contains(&needle))
        }) {
            rows.push(row)
        }
    }
    if let Some(i) = sort {
        rows.sort_by(|x, y| {
            let (a, b) = (&x[i], &y[i]);
            if a.is_empty() || b.is_empty() {
                a.is_empty().cmp(&b.is_empty())
            } else if q.s("order") == "desc" {
                compare(b, a)
            } else {
                compare(a, b)
            }
        })
    }
    let mut stats = vec![];
    for (i, k) in h.iter().enumerate() {
        let mut seen = HashSet::new();
        let (mut count, mut num, mut sum, mut lo, mut hi) =
            (0, 0, 0., f64::INFINITY, f64::NEG_INFINITY);
        for row in &rows {
            let s = &row[i];
            if s.is_empty() {
                continue;
            }
            seen.insert(s);
            count += 1;
            if let Some(x) = number(s) {
                num += 1;
                sum += x;
                lo = lo.min(x);
                hi = hi.max(x)
            }
        }
        ensure!(sum.is_finite(), "numeric sum overflow");
        let mut st = json!({"column":k,"non_empty":count,"unique":seen.len(),"numeric":num});
        if num > 0 {
            st["min"] = json!(lo);
            st["max"] = json!(hi);
            st["sum"] = json!(sum);
            st["mean"] = json!(sum / num as f64)
        }
        stats.push(st)
    }
    let mut out = json!({
        "columns": h,
        "rows": &rows[..rows.len().min(200)],
        "stats": stats,
        "total": total,
        "matched": rows.len(),
        "delimiter": delim,
        "truncated": !r.s.is_empty()
    });
    if !q.s("export").is_empty() {
        out["export"] = json!(export(q.s("export"), &h, &rows)?)
    }
    Ok(out)
}

#[test]
fn punctuation() {
    let v = csv_explore(&Query(
        json!({"input":"Last, First;Score\nAda;3\nBob;12","sort_column":"Score"}),
    ))
    .unwrap();
    assert_eq!(v["delimiter"], ";");
    assert_eq!(v["rows"][0][1], "3")
}

#[test]
fn preview_limits() {
    let input = format!("a;b\n{}", "\"x|y\";2\n".repeat(5001));
    let v = csv_explore(&Query(
        json!({"input":input,"delimiter":"semicolon","export":"markdown"}),
    ))
    .unwrap();
    assert_eq!(v["truncated"], true);
    assert_eq!(v["total"], 5000);
    assert_eq!(v["rows"].as_array().unwrap().len(), 200);
    assert_eq!(v["export"].as_str().unwrap().matches(r"x\|y").count(), 5000);
    for input in ["", "a;a\nx;y", "a;b\n1", "\"broken"] {
        assert!(csv_explore(&Query(json!({"input":input,"delimiter":"semicolon"}))).is_err());
    }
}
