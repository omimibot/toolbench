use super::*;
use crate::convert::csv;
use std::cmp::Ordering;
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
                    csv::write_row(&mut out, row)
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
    let input = csv::normalize(q.s("input"));
    let reader = |delim| csv::Reader::new(&input, delim);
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
            pick.unwrap_or(',')
        }
        _ => bail!(bad),
    };
    let mut r = reader(delim);
    let h = r
        .row()?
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
        let Some(row) = r.row()? else { break };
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
        "truncated": r.remaining()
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
    .expect("punctuation fixture");
    assert_eq!(v["delimiter"], ";");
    assert_eq!(v["rows"][0][1], "3")
}

#[test]
fn preview_limits() {
    let input = format!("a;b\n{}", "\"x|y\";2\n".repeat(5001));
    let v = csv_explore(&Query(
        json!({"input":input,"delimiter":"semicolon","export":"markdown"}),
    ))
    .expect("preview limits fixture");
    assert_eq!(v["truncated"], true);
    assert_eq!(v["total"], 5000);
    assert_eq!(v["rows"].as_array().expect("expected array").len(), 200);
    assert_eq!(
        v["export"]
            .as_str()
            .expect("expected string")
            .matches(r"x\|y")
            .count(),
        5000
    );
    for input in ["", "a;a\nx;y", "a;b\n1", "\"broken"] {
        assert!(csv_explore(&Query(json!({"input":input,"delimiter":"semicolon"}))).is_err());
    }
}
