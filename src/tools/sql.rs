use super::*;
fn word(c: u8) -> bool {
    !c.is_ascii() || c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$')
}

fn compact(s: &str) -> bool {
    matches!(s, "=" | "<>" | "<=" | ">=" | "!=" | "<" | ">" | ",")
}

#[derive(PartialEq)]
enum Kind {
    Word,
    Line,
    Comment,
    Other,
}

fn token(s: &str, dialect: &str, dollar: &Regex) -> Result<(usize, Kind)> {
    let b = s.as_bytes();
    let c = b[0];
    let mut n = 1;
    let bad = "unterminated SQL literal or comment";
    let prefix = b.get(1) == Some(&b'\'') && b"eEnNxXbB".contains(&c);
    if s.starts_with("--") || c == b'#' && dialect == "mysql" {
        return Ok((s.find(['\r', '\n']).unwrap_or(s.len()), Kind::Line));
    }
    if s.starts_with("/*") {
        let mut depth = 1;
        n = 2;
        while depth != 0 {
            ensure!(n < b.len(), bad);
            if b[n..].starts_with(b"*/") {
                depth -= 1;
                n += 2
            } else if dialect == "postgresql" && b[n..].starts_with(b"/*") {
                depth += 1;
                n += 2
            } else {
                n += 1
            }
        }
        return Ok((n, Kind::Comment));
    }
    if let Some(tag) = dollar.find(s) {
        let tag = tag.as_str();
        n = s[tag.len()..].find(tag).ok_or_else(|| anyhow!(bad))? + tag.len() * 2
    } else if matches!(c, b':' | b'@') && b.get(1).is_some_and(|&x| word(x)) {
        while n < b.len() && word(b[n]) {
            n += 1
        }
    } else if prefix || matches!(c, b'"' | b'\'' | b'`') || c == b'[' && dialect == "sqlite" {
        let end = if prefix {
            n += 1;
            b'\''
        } else if c == b'[' {
            b']'
        } else {
            c
        };
        loop {
            ensure!(n < b.len(), bad);
            let x = b[n];
            n += 1;
            if x == b'\\' && (dialect == "mysql" || matches!(c, b'e' | b'E')) {
                n += 1;
                continue;
            }
            if x == end {
                if b.get(n) == Some(&end) {
                    n += 1
                } else {
                    break;
                }
            }
        }
    } else if word(c) {
        while n < b.len() && word(b[n]) {
            n += 1
        }
        return Ok((n, Kind::Word));
    } else {
        let ops = b"=<>!|:+-*/%&~^?";
        if ops.contains(&c) {
            while n < b.len()
                && ops.contains(&b[n])
                && !b[n..].starts_with(b"/*")
                && !b[n..].starts_with(b"--")
            {
                n += 1
            }
        }
    }
    Ok((n, Kind::Other))
}

pub(super) fn sql(q: &Query) -> Result<Value> {
    const CLAUSES:&str="SELECT FROM WHERE JOIN LEFT RIGHT FULL INNER CROSS GROUP ORDER HAVING LIMIT OFFSET INSERT UPDATE DELETE CREATE WITH SET VALUES RETURNING UNION ON AND OR";
    const WORDS:&str="BY AS INTO OUTER ALL DISTINCT ASC DESC TABLE INDEX VIEW DROP ALTER PRIMARY KEY DEFAULT NULL NOT IN IS LIKE BETWEEN EXISTS CASE WHEN THEN ELSE END TRUE FALSE RECURSIVE IF UNIQUE REFERENCES COUNT SUM MAX MIN AVG OVER PARTITION FETCH FIRST ONLY CONFLICT DO NOTHING CAST";
    let dialect = q.s("dialect").to_lowercase();
    let min = q.s("mode") == "minify";
    let dollar = Regex::new(r"^\$(?:[a-zA-Z_][a-zA-Z_0-9]*)?\$")?;
    let mut s = q.s("input");
    let mut out = String::new();
    let mut prev = String::new();
    let mut line = false;
    let mut depth = 0;
    let mut sub = HashSet::new();
    let mut ctes = HashSet::new();
    let mut cases = 0usize;
    let mut next_cte = false;
    loop {
        s = s.trim_start_matches([' ', '\t', '\r', '\n']);
        if s.is_empty() {
            break;
        }
        let (n, kind) = token(s, &dialect, &dollar)?;
        let (mut v, rest) = s.split_at(n);
        s = rest;
        let comment = matches!(kind, Kind::Comment | Kind::Line);
        let key = if kind == Kind::Word {
            v.to_ascii_uppercase()
        } else {
            v.to_owned()
        };
        let lower;
        let clause = kind == Kind::Word && CLAUSES.split_whitespace().any(|k| k == key);
        if kind == Kind::Word && (clause || WORDS.split_whitespace().any(|k| k == key)) {
            v = if q.s("case") == "lower" {
                lower = key.to_lowercase();
                &lower
            } else {
                &key
            }
        }
        let close = v == ")" && sub.remove(&depth);
        if v == ")" && depth > 0 {
            depth -= 1
        }
        if prev == "(" && matches!(key.as_str(), "SELECT" | "WITH") {
            sub.insert(depth);
        }
        if key == "WITH" {
            ctes.insert(depth);
        }
        if matches!(
            key.as_str(),
            "SELECT" | "INSERT" | "DELETE" | "UPDATE" | ";" | ")"
        ) {
            ctes.remove(&(depth + usize::from(v == ")")));
        }
        let branch = cases > 0 && matches!(key.as_str(), "WHEN" | "ELSE" | "END");
        if key == "END" {
            cases = cases.saturating_sub(1);
        }
        let join = key == "JOIN"
            && matches!(
                prev.as_str(),
                "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS"
            );
        let split = clause
            && !join
            && !matches!(
                (prev.as_str(), key.as_str()),
                ("DELETE", "FROM") | ("DO", "UPDATE")
            );
        let newline =
            line || !min && (close || prev == ";" || comment || split || branch || next_cte);
        next_cte = v == "," && prev == ")" && ctes.contains(&depth);
        if key == "CASE" {
            cases += 1;
        }
        let tight = min && (compact(v) || compact(&prev)) && !comment && !prev.starts_with("/*");
        let func = v == "(" && matches!(prev.as_str(), "COUNT" | "SUM" | "MAX" | "MIN" | "AVG");
        if !out.is_empty() {
            if newline {
                out.push('\n');
                if !min {
                    let extra = usize::from(matches!(key.as_str(), "AND" | "OR" | "ON"));
                    out += &"  ".repeat((depth + extra + cases).min(32))
                }
            } else if !tight
                && !func
                && !matches!(v, "," | ";" | ")" | "." | "::")
                && !matches!(prev.as_str(), "." | "(" | "::")
            {
                out.push(' ')
            }
        }
        ensure!(
            out.len() + v.len() <= 8 << 20,
            "formatted SQL exceeds 8 MiB"
        );
        out += v;
        if v == "(" {
            depth += 1
        }
        prev = key;
        line = kind == Kind::Line
    }
    Ok(json!({"output":out}))
}

#[test]
fn literals() {
    for (d, s) in [
        ("postgresql", "select $$from$$ from x"),
        ("mysql", "select `from` # from\nfrom x"),
        ("sqlite", "select [from] /* Keep */ from t"),
    ] {
        let v = sql(&Query(json!({"input":s,"dialect":d}))).expect("literals fixture");
        let out = v["output"].as_str().expect("expected string");
        assert!(out.contains("\nFROM ") && out.contains("from"))
    }
    assert!(sql(&Query(json!({"input":"select 'oops"}))).is_err())
}
