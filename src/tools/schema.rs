use super::*;
use document::child;
use std::collections::BTreeSet;
pub(super) fn kind(v: &Value) -> &'static str {
    match v {
        Value::Bool(_) => "boolean",
        Value::Null => "null",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
        Value::Number(n) => {
            if n.as_f64().is_some_and(|x| x.fract() == 0.) {
                "integer"
            } else {
                "number"
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Samples<'a> {
    pub objects: usize,
    pub fields: BTreeMap<&'a str, Vec<&'a Value>>,
    pub items: Vec<&'a Value>,
    pub types: BTreeSet<&'static str>,
}
impl<'a> Samples<'a> {
    pub fn collect(values: &[&'a Value], code: bool) -> Self {
        let mut group = Self::default();
        for &v in values {
            group.types.insert(if code && v.is_number() && !v.is_i64() {
                "number"
            } else {
                kind(v)
            });
            match v {
                Value::Object(o) => {
                    group.objects += 1;
                    for (k, x) in o {
                        group.fields.entry(k).or_default().push(x)
                    }
                }
                Value::Array(a) => group.items.extend(a),
                _ => (),
            }
        }
        if group.types.contains("number") {
            group.types.remove("integer");
        }
        group
    }
}

fn infer(values: &[&Value], depth: u8) -> Result<Value> {
    ensure!(depth <= 64, "sample exceeds 64 levels");
    let g = Samples::collect(values, false);
    let mut out = json!({});
    if g.types.len() == 1 {
        out["type"] = json!(g.types.first())
    } else if !g.types.is_empty() {
        out["type"] = json!(g.types)
    }
    if g.objects > 0 {
        let mut required = vec![];
        out["properties"] = json!({});
        for (k, v) in g.fields {
            if v.len() == g.objects {
                required.push(k)
            }
            out["properties"][k] = infer(&v, depth + 1)?
        }
        if !required.is_empty() {
            out["required"] = json!(required)
        }
    }
    if g.types.contains("array") {
        out["items"] = infer(&g.items, depth + 1)?
    }
    Ok(out)
}

fn choices(v: &Value) -> &[Value] {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(v))
}

const LIMIT: &str = "schema validation limit exceeded";
// Go's regexp package limits counted repetitions, including nested products.
// Inspect operators in the parsed tree so escaped braces and classes are literal.
fn pattern(p: &str) -> Result<Regex> {
    use regex_syntax::ast::{parse::Parser, Ast, ErrorKind, RepetitionKind, RepetitionRange};
    let error = |message: &str, part: &str| anyhow!("error parsing regexp: {message}: `{part}`");
    let ast = Parser::new().parse(p).map_err(|e| {
        let start = e.span().start.offset;
        let part = &p[start..e.span().end.offset];
        match e.kind() {
            ErrorKind::ClassUnclosed => error("missing closing ]", &p[start..]),
            ErrorKind::ClassRangeInvalid => error("invalid character class range", part),
            ErrorKind::GroupUnclosed => error("missing closing )", p),
            ErrorKind::GroupUnopened => error("unexpected )", p),
            ErrorKind::RepetitionMissing => {
                let rest = &p[start..];
                let op = if rest.starts_with('{') {
                    rest.split_inclusive('}').next().unwrap_or(rest)
                } else {
                    rest.get(..1).unwrap_or(part)
                };
                error("missing argument to repetition operator", op)
            }
            ErrorKind::RepetitionCountInvalid => error("invalid repeat count", part),
            ErrorKind::UnsupportedLookAround if part.starts_with("(?<") => {
                error("invalid named capture", &p[start..])
            }
            ErrorKind::UnsupportedLookAround => error("invalid or unsupported Perl syntax", part),
            ErrorKind::EscapeUnrecognized | ErrorKind::UnsupportedBackreference => {
                error("invalid escape sequence", part)
            }
            _ => anyhow!(e),
        }
    })?;
    // Visit in reverse source order so replacements preserve earlier offsets.
    let mut source = p.to_owned();
    let mut stack = vec![(&ast, 1u32)];
    while let Some((node, factor)) = stack.pop() {
        match node {
            Ast::Concat(c) => stack.extend(c.asts.iter().map(|a| (a, factor))),
            Ast::Alternation(c) => stack.extend(c.asts.iter().map(|a| (a, factor))),
            Ast::Group(g) => stack.push((&g.ast, factor)),
            Ast::ClassPerl(c) => {
                use regex_syntax::ast::ClassPerlKind;
                let class = match c.kind {
                    ClassPerlKind::Digit => "0-9",
                    ClassPerlKind::Space => r"\t\n\f\r ",
                    ClassPerlKind::Word => "a-zA-Z0-9_",
                };
                let negation = if c.negated { "^" } else { "" };
                source.replace_range(
                    c.span.start.offset..c.span.end.offset,
                    &format!("[{negation}{class}]"),
                );
            }
            Ast::Repetition(r) => {
                if let Ast::Repetition(inner) = r.ast.as_ref() {
                    return Err(error(
                        "invalid nested repetition operator",
                        &p[inner.op.span.start.offset..r.op.span.end.offset],
                    ));
                }
                let n = match r.op.kind {
                    RepetitionKind::Range(
                        RepetitionRange::Exactly(n)
                        | RepetitionRange::AtLeast(n)
                        | RepetitionRange::Bounded(_, n),
                    ) => n,
                    _ => 1,
                };
                if n > 1000 || factor * n > 1000 {
                    return Err(error(
                        "invalid repeat count",
                        &p[r.op.span.start.offset..r.op.span.end.offset],
                    ));
                }
                stack.push((&r.ast, factor * n))
            }
            _ => (),
        }
    }
    Ok(regex::RegexBuilder::new(&source)
        .size_limit(1 << 20)
        .dfa_size_limit(256 << 10)
        .build()?)
}

#[test]
fn schema_patterns() {
    assert_eq!(
        pattern("*abc").unwrap_err().to_string(),
        "error parsing regexp: missing argument to repetition operator: `*`"
    );
    assert!(!pattern(r"^\w+\d$")
        .expect("schema patterns fixture")
        .is_match("é1"));
    for bad in ["[", "a{1001}", "a**", "(?=x)", "a{1,1002}"] {
        assert!(pattern(bad).is_err())
    }
    assert!(pattern(r"^\{1001\}$")
        .expect("schema patterns fixture")
        .is_match("{1001}"));
}

struct Validator {
    patterns: BTreeMap<String, Regex>,
    errors: Vec<String>,
    budget: usize,
}

impl Validator {
    fn prepare(&mut self, s: &Value, d: u8) -> Result<()> {
        ensure!(d <= 64, "schema exceeds 64 levels");
        if s.is_boolean() {
            return Ok(());
        }
        let o = s
            .as_object()
            .ok_or_else(|| anyhow!("expected schema object or boolean"))?;
        for (k, v) in o {
            let valid = match k.as_str() {
                "type" => {
                    let a = choices(v);
                    ensure!((1..=7).contains(&a.len()), "invalid schema type list");
                    ensure!(
                        a.iter().all(|t| matches!(
                            t.as_str(),
                            Some(
                                "object"
                                    | "array"
                                    | "null"
                                    | "string"
                                    | "number"
                                    | "integer"
                                    | "boolean"
                            )
                        )),
                        "unknown schema type"
                    );
                    true
                }
                "enum" => v.as_array().is_some_and(|a| !a.is_empty()),
                "required" => {
                    if let Some(a) = v.as_array() {
                        ensure!(
                            a.iter().all(Value::is_string),
                            "expected string in required"
                        )
                    }
                    v.is_array()
                }
                "properties" => {
                    if let Some(p) = v.as_object() {
                        for sub in p.values() {
                            self.prepare(sub, d + 1)?
                        }
                    }
                    v.is_object()
                }
                "items" | "additionalProperties" => {
                    self.prepare(v, d + 1)?;
                    true
                }
                "minimum" | "maximum" => v.as_f64().is_some(),
                "minItems" | "maxItems" | "minLength" | "maxLength" => {
                    v.as_f64().is_some_and(|x| x >= 0. && x.fract() == 0.)
                }
                "pattern" => {
                    let p = v
                        .as_str()
                        .filter(|p| p.len() <= 4096)
                        .ok_or_else(|| anyhow!("expected pattern string up to 4096 bytes"))?;
                    if !self.patterns.contains_key(p) {
                        ensure!(
                            self.patterns.len() < 64,
                            "schema exceeds 64 distinct patterns"
                        );
                        self.patterns.insert(p.into(), pattern(p)?);
                    }
                    true
                }
                _ => true,
            };
            ensure!(valid, "invalid schema keyword {k}")
        }
        Ok(())
    }
    fn spend(&mut self, n: usize) -> Result<()> {
        ensure!(self.budget >= n && self.errors.len() < 1000, LIMIT);
        self.budget -= n;
        Ok(())
    }
    fn check(&mut self, v: &Value, s: &Value, p: &str, d: u8) -> Result<()> {
        ensure!(d <= 64, LIMIT);
        self.spend(p.len() + 1)?;
        let mut fail = |msg: &str| self.errors.push(format!("{p}: {msg}"));
        if let Some(b) = s.as_bool() {
            if !b {
                fail("value forbidden")
            }
            return Ok(());
        }
        if let Some(t) = s.get("type") {
            let actual = kind(v);
            if !choices(t)
                .iter()
                .any(|x| x == actual || x == "number" && actual == "integer")
            {
                let expected = t.as_str().map(str::to_owned).unwrap_or_else(|| {
                    format!(
                        "[{}]",
                        choices(t)
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                });
                fail(&format!("expected {expected}, got {actual}"));
                return Ok(());
            }
        }
        if s.get("const").is_some_and(|x| !equal(x, v)) {
            fail("does not match const")
        }
        if let Some(a) = s["enum"].as_array() {
            ensure!(self.budget >= a.len(), LIMIT);
            self.budget -= a.len();
            if !a.iter().any(|x| equal(x, v)) {
                fail("not in enum")
            }
        }
        let mut bounds = |x: f64, lo: &str, hi: &str| {
            for (k, low) in [(lo, true), (hi, false)] {
                if let Some(y) = s[k].as_f64() {
                    if low && x < y || !low && x > y {
                        fail(&format!("{k} is {y}"))
                    }
                }
            }
        };
        match v {
            Value::Number(n) => bounds(
                n.as_f64().ok_or_else(|| anyhow!("number out of range"))?,
                "minimum",
                "maximum",
            ),
            Value::String(x) => {
                bounds(x.chars().count() as f64, "minLength", "maxLength");
                if let Some(pattern) = s["pattern"].as_str() {
                    if !self.patterns[pattern].is_match(x) {
                        fail("pattern mismatch")
                    }
                }
            }
            Value::Array(a) => {
                bounds(a.len() as f64, "minItems", "maxItems");
                if let Some(rule) = s.get("items") {
                    for (i, x) in a.iter().enumerate() {
                        self.check(x, rule, &format!("{p}[{i}]"), d + 1)?
                    }
                }
            }
            Value::Object(o) => {
                if let Some(keys) = s["required"].as_array() {
                    for key in keys {
                        let k = key
                            .as_str()
                            .ok_or_else(|| anyhow!("invalid required key"))?;
                        self.spend(p.len() + k.len() + 1)?;
                        if !o.contains_key(k) {
                            self.errors.push(format!("{}: required", child(p, k)))
                        }
                    }
                }
                for (k, x) in o {
                    if let Some(rule) = s["properties"]
                        .get(k)
                        .or_else(|| s.get("additionalProperties"))
                    {
                        self.check(x, rule, &child(p, k), d + 1)?
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            // Floating point rounding must not alias distinct integer IDs.
            if (x.is_i64() || x.is_u64()) && (y.is_i64() || y.is_u64()) {
                x == y
            } else {
                x == y || x.as_f64().zip(y.as_f64()).is_some_and(|(a, b)| a == b)
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| equal(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| equal(v, w)))
        }
        _ => a == b,
    }
}

pub(super) fn json_schema(q: &Query) -> Result<Value> {
    ensure!(
        q.s("input").len() + q.s("schema").len() <= 512 << 10,
        "schema and sample exceed 512 KiB"
    );
    let v = document::decode(q.s("input"))?;
    match q.s("mode") {
        "infer" => {
            let mut s = infer(&[&v], 0)?;
            s["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
            Ok(json!({"schema":s}))
        }
        "validate" => {
            let mut rule: Value = document::decode(q.s("schema"))?;
            if let Some(s) = rule.as_str() {
                rule = document::decode(s)?
            }
            let mut c = Validator {
                patterns: BTreeMap::new(),
                errors: vec![],
                budget: 8 << 20,
            };
            c.prepare(&rule, 0)?;
            c.check(&v, &rule, "$", 0)?;
            c.errors.sort();
            Ok(json!({"valid":c.errors.is_empty(),"errors":c.errors}))
        }
        _ => bail!("choose infer or validate"),
    }
}

#[test]
fn constraints() {
    let sample = json!([{"a":1,"b":true,"c":null},{"a":2.2,"b":"test"}]);
    let schema = infer(&[&sample], 0).expect("constraints fixture");
    let q = Query(json!({"input":"[{\"a\":false}]","mode":"validate","schema":schema.to_string()}));
    assert_eq!(
        json_schema(&q).expect("constraints fixture")["errors"],
        json!(["$[0].a: expected number, got boolean", "$[0].b: required"])
    );
}
