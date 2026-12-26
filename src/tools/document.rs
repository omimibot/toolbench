use super::*;
use std::collections::BTreeSet;
const LIMIT: &str = "JSON exceeds depth, work or result limit";
fn parse(s: &str) -> Result<Value> {
    ensure!(crate::convert::data::json_depth_ok(s), LIMIT);
    let mut stream = serde_json::Deserializer::from_str(s).into_iter::<Value>();
    let v = stream
        .next()
        .ok_or_else(|| anyhow!("EOF"))?
        .map_err(|e| syntax(s, e, true))?;
    ensure!(stream.next().is_none(), "expected one JSON value");
    Ok(v)
}

pub(super) fn child(p: &str, k: &str) -> String {
    if k.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && k.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    {
        format!("{p}.{k}")
    } else {
        format!("{p}['{}']", k.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

struct Results {
    budget: usize,
    rows: Vec<Value>,
}

impl Results {
    fn new() -> Self {
        Self {
            budget: 8 << 20,
            rows: vec![],
        }
    }
    fn spend(&mut self, n: usize) -> Result<()> {
        ensure!(n <= self.budget, LIMIT);
        self.budget -= n;
        Ok(())
    }
    fn add(&mut self, p: &str, mut row: Value, query: bool) -> Result<()> {
        ensure!(self.rows.len() < 1000, LIMIT);
        let formatted = json_escape(serde_json::to_string_pretty(if query {
            &row["value"]
        } else {
            &row
        })?);
        self.spend(formatted.len())?;
        row["formatted"] = json!(formatted);
        row["path"] = json!(p);
        self.rows.push(row);
        Ok(())
    }
    fn diff(&mut self, p: &str, a: Option<&Value>, b: Option<&Value>) -> Result<()> {
        self.spend(p.len() + 8)?;
        let kind = match (a, b) {
            (None, _) => "added",
            (_, None) => "removed",
            (Some(Value::Object(x)), Some(Value::Object(y))) => {
                for k in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
                    self.diff(&child(p, k), x.get(k), y.get(k))?
                }
                return Ok(());
            }
            (Some(Value::Array(x)), Some(Value::Array(y))) => {
                // Align unchanged elements around insertions and deletions.
                // Bound lookahead to keep large, unrelated arrays linear.
                let suffix = x
                    .iter()
                    .rev()
                    .zip(y.iter().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let (x, y) = (&x[..x.len() - suffix], &y[..y.len() - suffix]);
                let (mut i, mut j) = (0, 0);
                while i < x.len() || j < y.len() {
                    let (old, new) = (x.get(i), y.get(j));
                    if old == new {
                        i += 1;
                        j += 1;
                        continue;
                    }
                    let skip = |a: &[Value], b: Option<&Value>| {
                        a.iter()
                            .take(32)
                            .position(|v| Some(v) == b)
                            .unwrap_or(usize::MAX)
                    };
                    let remove = skip(&x[i..], new);
                    let add = skip(&y[j..], old);
                    if new.is_none() || remove < add {
                        self.diff(&format!("{p}[{i}]"), old, None)?;
                        i += 1;
                    } else if old.is_none() || add < remove {
                        self.diff(&format!("{p}[{j}]"), None, new)?;
                        j += 1;
                    } else {
                        self.diff(&format!("{p}[{j}]"), old, new)?;
                        i += 1;
                        j += 1;
                    }
                }
                return Ok(());
            }
            _ if a == b => return Ok(()),
            _ => "changed",
        };
        let mut row = json!({});
        if let Some(x) = a {
            row["old"] = x.clone()
        }
        if let Some(x) = b {
            row["new"] = x.clone()
        }
        self.add(p, row, false)?;
        self.rows.last_mut().expect("add appended a diff row")["type"] = json!(kind);
        Ok(())
    }
    fn visit(&mut self, p: &str, v: &Value, steps: &[Step]) -> Result<()> {
        self.spend(p.len() + 16)?;
        let Some((step, rest)) = steps.split_first() else {
            return self.add(p, json!({"value":v}), true);
        };
        if let Step::Key(k, _) = step {
            if let Some(c) = v.get(k) {
                self.visit(&child(p, k), c, rest)?
            }
        }
        if matches!(step, Step::Key(_, true) | Step::Index("*")) {
            let next = if matches!(step, Step::Key(..)) {
                steps
            } else {
                rest
            };
            match v {
                Value::Object(o) => {
                    for (k, c) in o {
                        self.visit(&child(p, k), c, next)?
                    }
                }
                Value::Array(a) => {
                    for (i, c) in a.iter().enumerate() {
                        self.visit(&format!("{p}[{i}]"), c, next)?
                    }
                }
                _ => (),
            }
        } else if let (Value::Array(a), Step::Index(idx)) = (v, step) {
            let mut i = idx.parse::<i64>()?;
            if i < 0 {
                i += a.len() as i64
            }
            if let Some(x) = a.get(i as usize) {
                self.visit(&format!("{p}[{i}]"), x, rest)?
            }
        }
        Ok(())
    }
}

enum Step<'a> {
    Key(String, bool),
    Index(&'a str),
}

pub(super) fn json_query(q: &Query) -> Result<Value> {
    let mut s = q
        .s("path")
        .strip_prefix('$')
        .filter(|s| s.len() <= 4096)
        .ok_or_else(|| anyhow!("expected JSONPath starting with $"))?;
    let re = Regex::new(
        r"^(?:(\.\.?)([a-zA-Z_][a-zA-Z_0-9-]*)|\['((?:[^'\\]|\\['\\])*)'\]|\[(\*|-?[0-9]+)\])",
    )?;
    let mut steps = vec![];
    while !s.is_empty() {
        let m = re
            .captures(s)
            .filter(|_| steps.len() < 64)
            .ok_or_else(|| anyhow!("invalid or excessive JSONPath selectors"))?;
        steps.push(if let Some(v) = m.get(4) {
            Step::Index(v.as_str())
        } else if let Some(k) = m.get(3) {
            Step::Key(k.as_str().replace("\\'", "'").replace("\\\\", "\\"), false)
        } else {
            Step::Key(m[2].to_owned(), &m[1] == "..")
        });
        s = &s[m[0].len()..]
    }
    let mut r = Results::new();
    r.visit("$", &parse(q.s("input"))?, &steps)?;
    Ok(json!({"count":r.rows.len(),"matches":r.rows}))
}

pub(super) fn json_diff(q: &Query) -> Result<Value> {
    let mut r = Results::new();
    r.diff(
        "$",
        Some(&parse(q.s("input"))?),
        Some(&parse(q.s("other"))?),
    )?;
    let mut summary = json!({});
    for k in ["added", "removed", "changed"] {
        summary[k] = json!(r.rows.iter().filter(|row| row["type"] == k).count())
    }
    Ok(json!({"entries":r.rows,"summary":summary}))
}

#[test]
fn selectors() {
    let q = Query(
        json!({"path":"$['a.b'][-1].x","input":r#"{"a.b":[{"x":1},{"x":9007199254740993}]}"#}),
    );
    assert_eq!(
        json_query(&q).expect("selectors fixture")["matches"][0]["formatted"],
        "9007199254740993"
    );
    assert!(parse(&format!("{}{}", "[".repeat(65), "]".repeat(65))).is_err())
}

// Report syntax errors in the vocabulary used by encoding/json. A streaming
// document read distinguishes an incomplete value from an empty stream.
pub(super) fn syntax(s: &str, e: serde_json::Error, stream: bool) -> anyhow::Error {
    if e.is_eof() {
        return anyhow!(if stream {
            "unexpected EOF"
        } else {
            "unexpected end of JSON input"
        });
    }
    let line = s.split('\n').nth(e.line().saturating_sub(1)).unwrap_or("");
    let i = e.column().saturating_sub(1);
    let Some(&c) = line.as_bytes().get(i) else {
        return e.into();
    };
    let ch = line[line.floor_char_boundary(i)..]
        .chars()
        .next()
        .unwrap_or_default();
    let message = e.to_string();
    let what = message.split(" at line ").next().unwrap_or("");
    let context = match what {
        "expected value" => "looking for beginning of value",
        "key must be a string" => "looking for beginning of object key string",
        "expected `:`" => "after object key",
        "expected `,` or `}`" => "after object key:value pair",
        "expected `,` or `]`" => "after array element",
        "trailing characters" => "after top-level value",
        "trailing comma" if c == b'}' => "looking for beginning of object key string",
        "trailing comma" => "looking for beginning of value",
        "invalid escape" => return anyhow!("invalid escape sequence `\\{}` in string", ch),
        "expected ident" => {
            let prefix = &line.as_bytes()[..i];
            for word in ["true", "false", "null"] {
                for n in 1..word.len() {
                    if prefix.ends_with(&word.as_bytes()[..n]) {
                        return anyhow!(
                            "invalid character {:?} in literal {word} (expecting {:?})",
                            ch,
                            word.as_bytes()[n] as char
                        );
                    }
                }
            }
            return e.into();
        }
        _ => return e.into(),
    };
    anyhow!("invalid character {ch:?} {context}")
}

pub(super) fn decode(s: &str) -> Result<Value> {
    ensure!(crate::convert::data::json_depth_ok(s), LIMIT);
    serde_json::from_str(s).map_err(|e| syntax(s, e, false))
}
