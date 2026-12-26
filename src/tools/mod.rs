use anyhow::{anyhow, bail, ensure, Result};
use data_encoding::{BASE64, BASE64_NOPAD, HEXLOWER, HEXLOWER_PERMISSIVE, HEXUPPER};
use regex::Regex;
use serde::de::{Deserializer, Error, MapAccess, Visitor};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

mod ascii;
mod audit;
mod binary;
mod calendar;
mod codecs;
mod color;
mod commands;
mod crypto;
mod csvview;
mod devutil;
mod document;
mod files;
mod generate;
mod logs;
mod markup;
mod network;
mod numbers;
mod parse;
mod rename;
mod scaffold;
mod schema;
mod sql;
mod text;
mod typegen;
mod web;
pub(crate) use numbers::catalog;
pub(crate) use rename::Renamer;
#[derive(Clone, Copy)]
pub(crate) struct Route {
    pub limit: usize,
    pub general: bool,
    name: &'static str,
    fields: &'static str,
}
const GENERAL: &str = concat!(
    "host secret algorithm style format port payload precision length count ",
    "input other path data target mode expected crib steps samples"
);
const RENAME: &str = "path find replace template case preview regex recursive include_dirs";
pub(crate) fn route(path: &str) -> Option<Route> {
    let path = path.strip_prefix("/api/")?;
    let &(name, limit, fields) = ROUTES.iter().find(|r| r.0 == path)?;
    Some(Route {
        name,
        limit,
        fields,
        general: fields == GENERAL && limit == 6 << 20,
    })
}
const ROUTES: &[(&str, usize, &str)] = &[
    ("dev/json", 6 << 20, GENERAL),
    ("dev/jwt", 6 << 20, GENERAL),
    ("dev/hash", 6 << 20, GENERAL),
    ("dev/diff", 6 << 20, GENERAL),
    ("dev/time", 6 << 20, GENERAL),
    ("dev/timezones", 512 << 10, "input other"),
    ("dev/cron", 6 << 20, GENERAL),
    ("dev/secrets", 6 << 20, GENERAL),
    ("dev/mock", 512 << 10, "mode input format count"),
    ("dev/color", 6 << 20, GENERAL),
    ("dev/ascii", 6 << 20, GENERAL),
    ("convert/svg", 6 << 20, GENERAL),
    ("convert/xml", 512 << 10, "input mode"),
    (
        "convert/qr",
        512 << 10,
        "mode input ssid password security name phone email subject body hidden",
    ),
    ("convert/jsx", 512 << 10, "input"),
    ("convert/css", 512 << 10, "input mode"),
    ("dev/json-query", 512 << 10, GENERAL),
    ("dev/json-diff", 512 << 10, GENERAL),
    ("dev/json-schema", 512 << 10, "mode input schema"),
    ("dev/json-types", 512 << 10, "input root language"),
    (
        "dev/csv-explore",
        4 << 20,
        "input delimiter search order export search_column sort_column",
    ),
    ("dev/curl", 512 << 10, "input"),
    ("dev/docker-compose", 512 << 10, "input"),
    ("dev/sql", 512 << 10, "input mode dialect case"),
    ("dev/markdown", 512 << 10, "input"),
    ("dev/text", 512 << 10, "input mode base"),
    ("dev/calc", 512 << 10, "mode input speed op other"),
    ("dev/units", 512 << 10, "category from to value"),
    (
        "dev/math",
        512 << 10,
        "mode input x y principal annual_rate months",
    ),
    ("dev/env-diff", 512 << 10, "input other"),
    ("dev/gitignore", 512 << 10, "presets"),
    (
        "dev/nginx",
        512 << 10,
        "domain mode upstream tls gzip websocket security_headers",
    ),
    ("dev/template", 512 << 10, "template data strict"),
    ("disk/rename/history", 0, RENAME),
    ("analyze/entities", 512 << 10, "input"),
    (
        "analyze/hex",
        180 << 20,
        "input data path other search other_data other_path search_mode offset length diff",
    ),
    ("analyze/protobuf", 8 << 20, "input encoding"),
    ("analyze/ua", 512 << 10, "input"),
    ("ctf/chain", 6 << 20, GENERAL),
    ("ctf/classic", 512 << 10, "input algorithm mode format key"),
    ("ctf/decode", 6 << 20, GENERAL),
    ("ctf/inspect", 6 << 20, GENERAL),
    ("dev/cidr", 6 << 20, GENERAL),
    ("disk/analyze", 6 << 20, GENERAL),
    ("disk/duplicates", 6 << 20, GENERAL),
    ("disk/rename/apply", 16384, RENAME),
    ("disk/rename/preview", 16384, RENAME),
    ("disk/rename/undo", 16384, RENAME),
    ("logs/analyze", 6 << 20, GENERAL),
    ("logs/ctf", 6 << 20, GENERAL),
    ("probe", 6 << 20, GENERAL),
    ("security/archive", 6 << 20, GENERAL),
    (
        "security/certgen",
        512 << 10,
        "mode sans org key_type common_name validity_days",
    ),
    ("security/hmac", 512 << 10, "algorithm key message expected"),
    ("security/http-headers", 512 << 10, GENERAL),
    ("security/ignore", 6 << 20, GENERAL),
    ("security/key-inspect", 512 << 10, "input other"),
    ("security/keygen", 512 << 10, "algorithm"),
    ("security/regex", 6 << 20, GENERAL),
    (
        "security/regex-test",
        512 << 10,
        "pattern flags input replacement",
    ),
    ("security/tls-inspect", 6 << 20, GENERAL),
    ("security/x509", 512 << 10, "input"),
    ("system/chmod", 512 << 10, "input umask bits"),
    ("system/dns", 6 << 20, GENERAL),
    (
        "system/http-client",
        2 << 20,
        "method url body headers allow_loopback",
    ),
    ("system/ip-convert", 512 << 10, "input"),
    ("system/mac", 512 << 10, "input mode"),
    ("system/manifest", 16 << 20, "path mode manifest"),
    (
        "system/search",
        512 << 10,
        "path query glob regex case_insensitive skip_hidden max_files max_file_bytes max_matches",
    ),
];
impl Route {
    pub fn decode(self, bytes: &[u8]) -> Option<Query> {
        let mut d = serde_json::Deserializer::from_slice(bytes);
        let q = (&mut d).deserialize_map(self).ok()?;
        d.end().ok()?;
        Some(q)
    }
    pub fn network(self) -> bool {
        matches!(
            self.name,
            "probe" | "system/http-client" | "system/dns" | "security/tls-inspect"
        )
    }
    pub async fn request(self, q: &Query) -> Result<Value> {
        network::run(self.name, q).await
    }
}
// Check every occurrence before merging case variants. A later valid value
// cannot hide an earlier type error. Reject unknown keys before buffering
// their values, especially for the large hex viewer request.
impl<'de> Visitor<'de> for Route {
    type Value = Query;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a tool request")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Query, A::Error> {
        let mut out = serde_json::Map::new();
        while let Some(k) = map.next_key::<String>()? {
            let k = k.to_ascii_lowercase();
            if !self.fields.split_whitespace().any(|name| name == k) {
                return Err(A::Error::custom("unknown field"));
            }
            let v = match k.as_str() {
                "months" | "base" | "port" | "precision" | "length" | "count" | "samples"
                | "offset" | "max_files" | "max_file_bytes" | "max_matches" | "validity_days" => {
                    Value::from(map.next_value::<Option<i64>>()?)
                }
                "strict" | "hidden" | "tls" | "websocket" | "gzip" | "security_headers"
                | "regex" | "case_insensitive" | "skip_hidden" | "diff" | "recursive"
                | "include_dirs" | "allow_loopback" => {
                    Value::from(map.next_value::<Option<bool>>()?)
                }
                "headers" | "bits" => {
                    let values = if k == "headers" {
                        json!(map.next_value::<Option<BTreeMap<String, Option<String>>>>()?)
                    } else {
                        json!(map.next_value::<Option<BTreeMap<String, Option<bool>>>>()?)
                    };
                    if let Value::Object(values) = values {
                        let dst = out.entry(k).or_insert_with(|| json!({}));
                        dst.as_object_mut()
                            .ok_or_else(|| A::Error::custom("expected object"))?
                            .extend(values);
                        continue;
                    }
                    Value::Null
                }
                "value" | "x" | "y" | "principal" | "annual_rate" => {
                    json!(map.next_value::<Option<f64>>()?)
                }
                "presets" | "steps" => json!(map.next_value::<Option<Vec<Option<String>>>>()?),
                "schema" | "payload" if matches!(self.name, "dev/jwt" | "dev/json-schema") => {
                    Value::from(map.next_value::<&serde_json::value::RawValue>()?.get())
                }
                "payload" => {
                    map.next_value::<serde::de::IgnoredAny>()?;
                    continue;
                }
                _ => Value::from(map.next_value::<Option<String>>()?),
            };
            if !v.is_null()
                || matches!(
                    k.as_str(),
                    "precision"
                        | "validity_days"
                        | "skip_hidden"
                        | "headers"
                        | "bits"
                        | "steps"
                        | "presets"
                )
            {
                if v.is_null() {
                    out.remove(&k);
                } else {
                    out.insert(k, v);
                }
            }
        }
        Ok(Query(Value::Object(out)))
    }
}
// Go's struct decoder accepts omitted and null fields as their zero value.
// Only top-level names are folded. Header and permission map keys are literal.
pub(crate) struct Query(Value);
impl Query {
    fn s(&self, k: &str) -> &str {
        self.0[k].as_str().unwrap_or_default()
    }
    fn n(&self, k: &str) -> i64 {
        self.0[k].as_i64().unwrap_or_default()
    }
    fn b(&self, k: &str) -> bool {
        self.0[k] == true
    }
    fn open(&self) -> Result<Box<dyn Read + '_>> {
        if !self.s("path").is_empty() {
            return Ok(Box::new(regular(self.s("path"))?));
        }
        if !self.s("data").is_empty() {
            return Ok(Box::new(std::io::Cursor::new(unbase64(self.s("data"))?)));
        }
        Ok(Box::new(self.s("input").as_bytes()))
    }
    fn read(&self) -> Result<Vec<u8>> {
        let limit = if self.s("path").is_empty() {
            4 << 20
        } else {
            64 << 20
        };
        let mut buf = vec![];
        self.open()?.take(limit + 1).read_to_end(&mut buf)?;
        ensure!(buf.len() <= limit as usize, "input exceeds {limit} bytes");
        Ok(buf)
    }
}
fn regular(path: &str) -> Result<std::fs::File> {
    ensure!(std::fs::metadata(path)?.is_file(), "expected regular file");
    Ok(std::fs::File::open(path)?)
}
// Go accepts unused low bits in the final Base64 digit. Decode in
// complete groups so the hex viewer only retains its requested page.
fn base64_page(s: &str, offset: usize, length: usize, limit: usize) -> Result<(Vec<u8>, usize)> {
    static DECODER: std::sync::LazyLock<data_encoding::Encoding> = std::sync::LazyLock::new(|| {
        let mut spec = BASE64.specification();
        spec.check_trailing_bits = false;
        spec.encoding().expect("valid base64 alphabet")
    });
    let mut buf = Vec::with_capacity(16384);
    let mut page = Vec::new();
    let mut size = 0;
    let mut append = |chunk: &[u8]| -> Result<()> {
        let bytes = DECODER.decode(chunk)?;
        let start = offset.saturating_sub(size).min(bytes.len());
        page.extend_from_slice(&bytes[start..(start + (length - page.len())).min(bytes.len())]);
        size += bytes.len();
        ensure!(size <= limit, "input exceeds 64 MiB");
        Ok(())
    };
    let mut padding = false;
    for c in s.bytes().filter(|c| !matches!(*c, b'\r' | b'\n')) {
        ensure!(!padding || c == b'=', "invalid base64 padding");
        padding = c == b'=';
        buf.push(c);
        if buf.len() == 16384 {
            append(&buf)?;
            buf.clear()
        }
    }
    append(&buf)?;
    Ok((page, size))
}
fn unbase64(s: &str) -> Result<Vec<u8>> {
    Ok(base64_page(s, 0, s.len(), usize::MAX)?.0)
}
fn unhex(s: &str) -> Result<Vec<u8>> {
    Ok(HEXLOWER_PERMISSIVE.decode(s.split_whitespace().collect::<String>().as_bytes())?)
}
pub(crate) fn run(route: Route, q: &Query, renamer: &Mutex<Renamer>) -> Result<Value> {
    match route.name {
        "dev/json" => devutil::json(q),
        "dev/jwt" => devutil::jwt(q),
        "dev/hash" => devutil::hash(q),
        "dev/diff" => devutil::diff(q),
        "dev/time" => calendar::time(q),
        "dev/timezones" => calendar::timezones(q),
        "dev/cron" => calendar::cron(q),
        "dev/secrets" => generate::secrets(q),
        "dev/mock" => generate::mock(q),
        "dev/color" => color::color(q),
        "dev/ascii" => ascii::ascii(q),
        "convert/svg" => markup::svg(q),
        "convert/xml" => markup::xml(q),
        "convert/qr" => web::qr(q),
        "convert/jsx" => web::jsx(q),
        "convert/css" => web::css(q),
        "dev/json-query" => document::json_query(q),
        "dev/json-diff" => document::json_diff(q),
        "dev/json-schema" => schema::json_schema(q),
        "dev/json-types" => typegen::json_types(q),
        "dev/csv-explore" => csvview::csv_explore(q),
        "dev/curl" => commands::curl(q),
        "dev/docker-compose" => commands::docker_compose(q),
        "dev/sql" => sql::sql(q),
        "dev/markdown" => text::markdown(q),
        "dev/text" => text::text(q),
        "dev/calc" => numbers::calc(q),
        "dev/units" => numbers::units(q),
        "dev/math" => numbers::math(q),
        "dev/env-diff" => scaffold::env_diff(q),
        "dev/gitignore" => scaffold::gitignore(q),
        "dev/nginx" => scaffold::nginx(q),
        "dev/template" => scaffold::template(q),

        "disk/analyze" | "disk/duplicates" => files::disk(q, route.name.ends_with("duplicates")),
        "system/search" => files::search(q),
        "system/manifest" => files::manifest(q),
        p if p.starts_with("disk/rename/") => renamer
            .lock()
            .map_err(|_| anyhow!("renamer unavailable"))?
            .run(&p["disk/rename/".len()..], q),
        "analyze/hex" => binary::hex(q),
        "analyze/protobuf" => binary::protobuf(q),
        "ctf/inspect" => binary::inspect(q),
        "security/archive" => binary::archive(q),
        "ctf/classic" => codecs::classic(q),
        "ctf/chain" => codecs::chain(q),
        "ctf/decode" => codecs::decode(q),
        "logs/analyze" | "logs/ctf" => logs::logs(q, route.name == "logs/ctf"),
        "security/regex" | "security/regex-test" | "security/http-headers" | "security/ignore" => {
            audit::run(route.name, q)
        }
        p if p.starts_with("security/") => crypto::run(p, q),
        p => parse::run(p, q),
    }
}
#[test]
fn route_contract() {
    assert_eq!(ROUTES.len(), 69);
    assert_eq!(ROUTES.iter().map(|r| r.0).collect::<HashSet<_>>().len(), 69);
    assert_eq!(
        ROUTES
            .iter()
            .filter(|r| route(&format!("/api/{}", r.0))
                .expect("route contract fixture")
                .general)
            .count(),
        24
    );
    let inventory = include_str!("../../tests/fixtures/api-f586a18.csv");
    for (name, _, _) in ROUTES {
        let route = route(&format!("/api/{name}")).expect("route contract fixture");
        let method = if route.limit == 0 { "GET" } else { "POST" };
        let size = if route.limit == 0 {
            String::new()
        } else {
            route.limit.to_string()
        };
        let group = if route.general { "general/4" } else { "" };
        let row = format!("{method},/api/{name},{size},{group}");
        assert!(inventory.lines().any(|line| line == row), "{row}");
        assert!(route.decode(b"{}").is_some());
        assert!(route.decode(br#"{"unexpected":null}"#).is_none(), "{name}");
    }
    assert!(Pattern::new("[^a-c]*.go", false)
        .expect("route contract fixture")
        .matches("x.go"));
    assert!(!Pattern::new("a*b", false)
        .expect("route contract fixture")
        .matches("a/b"));
}
#[test]
fn large_base64_page() {
    let bytes = vec![123; 40001];
    let encoded = BASE64.encode(&bytes);
    assert_eq!(
        base64_page(&encoded, 12000, 16384, 65536).expect("large base64 page fixture"),
        (vec![123; 16384], 40001)
    );
    assert!(base64_page(&encoded, 0, 1, 40000).is_err());
}
#[test]
fn strict_duplicate_fields() {
    let r = route("/api/probe").expect("strict duplicate fields fixture");
    assert!(r.decode(br#"{"Samples":false,"samples":1}"#).is_none());
    assert_eq!(
        r.decode(br#"{"Samples":2,"samples":null}"#)
            .expect("strict duplicate fields fixture")
            .n("samples"),
        2
    );
}

// Translate the subset shared by Go path.Match and filepath.Match to a
// linear-time matcher. Repeated stars must never recurse on user input.
enum Pattern<'a> {
    Literal(&'a str),
    Wild(Regex),
}
impl<'a> Pattern<'a> {
    fn new(pattern: &'a str, windows: bool) -> Result<Self> {
        if !pattern.contains(['*', '?', '[', '\\']) {
            return Ok(Self::Literal(pattern));
        }
        let bad = "syntax error in pattern";
        let mut re = String::from(r"\A");
        let mut chars = pattern.chars().peekable();
        let literal = |c: char| format!(r"\x{{{:x}}}", c as u32);
        while let Some(c) = chars.next() {
            match c {
                '*' => {
                    while chars.next_if_eq(&'*').is_some() {}
                    re.push_str("[^/]*")
                }
                '?' => re.push_str("[^/]"),
                '\\' if !windows => {
                    re.push_str(&literal(chars.next().ok_or_else(|| anyhow!(bad))?))
                }
                '[' => {
                    re.push('[');
                    if chars.next_if_eq(&'^').is_some() {
                        re.push('^')
                    }
                    let mut any = false;
                    loop {
                        if any && chars.next_if_eq(&']').is_some() {
                            break;
                        }
                        let mut get = || -> Result<char> {
                            match chars.next() {
                                None | Some('-' | ']') => bail!(bad),
                                Some('\\') if !windows => chars.next().ok_or_else(|| anyhow!(bad)),
                                Some(c) => Ok(c),
                            }
                        };
                        let lo = get()?;
                        re.push_str(&literal(lo));
                        if chars.next_if_eq(&'-').is_some() {
                            re.push('-');
                            let hi = match chars.next() {
                                None | Some('-' | ']') => bail!(bad),
                                Some('\\') if !windows => {
                                    chars.next().ok_or_else(|| anyhow!(bad))?
                                }
                                Some(c) => c,
                            };
                            re.push_str(&literal(hi))
                        }
                        any = true
                    }
                    re.push(']')
                }
                _ => re.push_str(&literal(c)),
            }
        }
        re.push_str(r"\z");
        Ok(Self::Wild(Regex::new(&re).map_err(|_| anyhow!(bad))?))
    }
    fn matches(&self, name: &str) -> bool {
        match self {
            Self::Literal(s) => *s == name,
            Self::Wild(re) => re.is_match(name),
        }
    }
}

fn json_escape(s: String) -> String {
    s.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
fn literal(s: &str) -> String {
    json_escape(json!(s).to_string())
}
fn html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}
fn url_escape(s: &str) -> String {
    codecs::url_encode(s.as_bytes())
}
