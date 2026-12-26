use super::*;
use schema::Samples;
use std::sync::LazyLock;
fn ident(s: &str, snake: bool) -> String {
    static PARTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[A-Z]+[a-z]*|[a-z]+|[0-9]+").expect("valid static regex"));
    let mut name = PARTS
        .find_iter(s)
        .map(|m| {
            let mut p = m.as_str().to_owned();
            if snake {
                p.make_ascii_lowercase()
            } else {
                p[..1].make_ascii_uppercase()
            }
            p
        })
        .collect::<Vec<_>>()
        .join(if snake { "_" } else { "" });
    if name.is_empty() {
        return "Field".into();
    }
    if name.as_bytes()[0].is_ascii_digit() {
        name.insert_str(0, if snake { "field_" } else { "Field" })
    }
    name
}

#[derive(Default)]
struct Names(BTreeMap<String, usize>);
impl Names {
    fn unique(&mut self, base: String) -> String {
        let mut s = base.clone();
        while self.0.contains_key(&s) {
            let n = self.0.get_mut(&base).expect("base name already allocated");
            *n += 1;
            s = format!("{base}{n}")
        }
        self.0.insert(s.clone(), 1);
        s
    }
}

struct Emitter<'a> {
    lang: &'a str,
    out: String,
    used: Names,
}

impl Emitter<'_> {
    fn render(
        &mut self,
        values: &[&Value],
        name: String,
        optional: bool,
        d: u8,
    ) -> Result<(String, bool)> {
        ensure!(d <= 64, "JSON nesting exceeds 64 levels");
        let mut g = Samples::collect(values, true);
        let nullable = g.types.remove("null");
        let kind = if g.types.len() == 1 {
            *g.types.first().expect("single collected type")
        } else {
            "any"
        };
        let index = match self.lang {
            "go" => 0,
            "typescript" => 1,
            "rust" => 2,
            _ => 3,
        };
        if nullable && g.types.is_empty() && index == 1 {
            return Ok(("null".into(), optional));
        }
        let mut ty = match kind {
            "any" if index == 1 && !g.types.is_empty() => {
                let mut variants = vec![];
                for t in &g.types {
                    let subset: Vec<_> = values
                        .iter()
                        .copied()
                        .filter(|v| schema::kind(v) == *t || *t == "number" && v.is_number())
                        .collect();
                    variants.push(self.render(&subset, name.clone(), false, d)?.0);
                }
                variants.join(" | ")
            }
            "object" => {
                let n = self.used.unique(name);
                self.object(&n, g, d)?;
                n
            }
            "array" => {
                let (item, _) = self.render(&g.items, name + "Item", false, d + 1)?;
                ["[]@", "Array<@>", "Vec<@>", "list[@]"][index].replace('@', &item)
            }
            _ => (match kind {
                "integer" => ["int64", "number", "i64", "int"],
                "number" => ["float64", "number", "f64", "float"],
                "boolean" => ["bool", "boolean", "bool", "bool"],
                "string" => ["string", "string", "String", "str"],
                _ => ["any", "unknown", "serde_json::Value", "Any"],
            })[index]
                .into(),
        };
        if nullable || optional && index != 1 {
            ty = ["*@", "@ | null", "Option<@>", "Optional[@]"][index].replace('@', &ty)
        }
        Ok((ty, nullable || optional))
    }
    fn object(&mut self, name: &str, g: Samples, d: u8) -> Result<()> {
        const RESERVED:&str="as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while abstract become box do final macro override priv typeof unsized virtual yield try gen and assert class def del except finally from global import is lambda nonlocal not or pass raise with";
        static TS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("^[a-zA-Z_$][a-zA-Z_$0-9]*$").expect("valid static regex"));
        let mut used = Names::default();
        let mut body = String::new();
        let mut go = vec![];
        for (key, v) in g.fields {
            let field = ident(key, false);
            let (ty, opt) = self.render(&v, field.clone(), v.len() < g.objects, d + 1)?;
            match self.lang {
                "go" => {
                    let id = used.unique(if field == "Id" { "ID".into() } else { field });
                    let tag = format!("json:{}", ascii::go_quote(key));
                    let tag = if tag.contains('`') {
                        ascii::go_quote(&tag)
                    } else {
                        format!("`{tag}`")
                    };
                    go.push((id, ty, tag))
                }
                "typescript" => {
                    let k = if TS.is_match(key)
                        && !RESERVED.split_whitespace().any(|word| word == key)
                        && !matches!(
                            key,
                            "default"
                                | "new"
                                | "switch"
                                | "case"
                                | "var"
                                | "interface"
                                | "export"
                                | "extends"
                                | "delete"
                                | "function"
                        ) {
                        key.into()
                    } else {
                        literal(key)
                    };
                    body += &format!("  {k}{}: {ty};\n", if opt { "?" } else { "" })
                }
                _ => {
                    let mut k = ident(key, true).to_ascii_lowercase();
                    if RESERVED.split_whitespace().any(|x| x == k) {
                        k.push('_')
                    }
                    let k = used.unique(k);
                    if self.lang == "rust" {
                        if k != key {
                            let mut lit = String::new();
                            for c in key.chars() {
                                match c {
                                    '"' | '\\' => {
                                        lit.push('\\');
                                        lit.push(c)
                                    }
                                    '\0'..='\x1f' | '\x7f' => {
                                        lit += &format!("\\u{{{:x}}}", c as u32)
                                    }
                                    _ => lit.push(c),
                                }
                            }
                            body += &format!("    #[serde(rename = \"{lit}\")]\n")
                        }
                        body += &format!("    pub {k}: {ty},\n")
                    } else {
                        body += &format!("    {k}: {ty}{}\n", if opt { " = None" } else { "" })
                    }
                }
            }
        }
        let code = match self.lang {
            "go" => {
                let a = go.iter().map(|x| x.0.len()).max().unwrap_or_default();
                let b = go.iter().map(|x| x.1.len()).max().unwrap_or_default();
                for (k, ty, tag) in go {
                    ensure!(body.len() + a + b < 16 << 20, "generated code too large");
                    body += &format!("\t{k:a$} {ty:b$} {tag}\n")
                }
                format!("type {name} struct {{\n{body}}}\n\n")
            }
            "typescript" => format!("export interface {name} {{\n{body}}}\n\n"),
            "rust" => {
                format!("#[derive(Debug, Clone, Serialize, Deserialize)]\npub struct {name} {{\n{body}}}\n\n")
            }
            _ => {
                if body.is_empty() {
                    body += "    pass\n"
                }
                format!("@dataclass(kw_only=True)\nclass {name}:\n{body}\n\n")
            }
        };
        ensure!(
            self.out.len() + code.len() <= 16 << 20,
            "generated code too large"
        );
        self.out += &code;
        Ok(())
    }
}

pub(super) fn json_types(q: &Query) -> Result<Value> {
    let v = document::decode(q.s("input"))?;
    let root = if q.s("root").trim().is_empty() {
        "Root"
    } else {
        q.s("root")
    };
    ensure!(root.len() <= 128, "root name exceeds 128 bytes");
    let mut root = ident(root, false);
    let reserved =
        "String Vec Option Optional Any Array Self Serialize Deserialize True False None";
    if reserved.split_whitespace().any(|x| x == root) {
        root += "Model"
    }
    let mut result = json!({});
    for lang in ["go", "typescript", "rust", "python"] {
        if !matches!(q.s("language"), "" | "all") && q.s("language") != lang {
            continue;
        }
        let mut used = Names::default();
        for n in reserved.split_whitespace() {
            used.unique(n.into());
        }
        if !v.is_object() {
            used.unique(root.clone());
        }
        let mut e = Emitter {
            used,
            lang,
            out: match lang {
                "rust" => "use serde::{Serialize, Deserialize};\n\n",
                "python" => {
                    "from dataclasses import dataclass\nfrom typing import Any, Optional\n\n"
                }
                _ => "",
            }
            .into(),
        };
        let (ty, _) = e.render(&[&v], root.clone(), false, 0)?;
        if !v.is_object() {
            e.out += &match lang {
                "go" => format!("type {root} {ty}"),
                "rust" => format!("pub type {root} = {ty};"),
                "typescript" => format!("export type {root} = {ty};"),
                _ => format!("{root} = {ty}"),
            }
        }
        result[lang] = json!(e.out.trim().to_owned() + "\n")
    }
    ensure!(
        result.as_object().is_some_and(|r| !r.is_empty()),
        "unsupported language"
    );
    Ok(result)
}

#[test]
fn nullable() {
    let v = json_types(&Query(
        json!({"input":r#"[{"id":1,"ok":true,"a":null},{"id":2.5,"a":"x"}]"#}),
    ))
    .expect("nullable fixture");
    for (k, part) in [
        ("rust", "Option<bool>"),
        ("python", "Optional[str]"),
        ("go", "float64"),
        ("typescript", "a?: string | null"),
    ] {
        assert!(v[k].as_str().expect("expected string").contains(part))
    }
}
