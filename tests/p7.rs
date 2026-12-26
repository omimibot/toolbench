mod common;
use common::Server;
use serde_json::json;
use std::io::{Read, Write};

#[test]
fn document_limits() {
    let s = Server::start();
    let nested = format!("{}0{}", "[".repeat(4000), "]".repeat(4000));
    for path in [
        "dev/json",
        "dev/json-types",
        "dev/json-schema",
        "dev/json-query",
        "dev/json-diff",
    ] {
        let mut q = json!({"input":nested});
        match path {
            "dev/json-schema" => q["mode"] = json!("infer"),
            "dev/json-query" => q["path"] = json!("$"),
            "dev/json-diff" => q["other"] = json!("[]"),
            _ => (),
        }
        assert!(s.call(path, q, 400)["error"]
            .as_str()
            .is_some_and(|e| e.contains("64") || e.contains("depth")));
    }
    for (from, input) in [
        ("json", nested),
        ("toml", format!("[{}a]\nx = 1", "a.".repeat(100))),
        (
            "yaml",
            (0..100).map(|n| format!("{}a:\n", " ".repeat(n))).collect(),
        ),
    ] {
        s.call(
            "convert/data",
            json!({"from":from,"to":"json","input":input}),
            400,
        );
    }
    let xml = format!("{}{}", "<a>".repeat(4000), "</a>".repeat(4000));
    assert_eq!(
        s.call("convert/xml", json!({"input":xml}), 400)["error"],
        "XML exceeds 256 levels"
    );
    let quoted = json!({"brackets": "[{".repeat(400)}).to_string();
    assert_eq!(
        s.post("dev/json", json!({"input":quoted,"mode":"validate"}))["valid"],
        true
    );
}

#[test]
fn array_edits_and_escaped_paths() {
    let s = Server::start();
    let original = json!({"a.b'\\":[1,2,3]}).to_string();
    let other = json!({"a.b'\\":[1,null,2,3]}).to_string();
    for (a, b, kind) in [(&original, &other, "added"), (&other, &original, "removed")] {
        let v = s.post("dev/json-diff", json!({"input":a,"other":b}));
        assert_eq!(v["entries"].as_array().expect("entries").len(), 1);
        let entry = &v["entries"][0];
        assert_eq!(entry["type"], kind);
        assert_eq!(entry["path"], r"$['a.b\'\\'][1]");
        let found = s.post(
            "dev/json-query",
            json!({"input":other,"path":entry["path"]}),
        );
        assert_eq!(found["count"], 1);
        assert!(found["matches"][0]["value"].is_null());
    }
}

#[test]
fn sql_tokens_and_clauses() {
    let s = Server::start();
    let input = r#"with a as (select 'it''s from' as "order"), b as (select 1) select case when x then `where` else 'end' end from a left outer join b on a.id=b.id -- join 'x'
where x /* order by */ group by x order by x"#;
    for mode in ["format", "minify"] {
        let v = s.post("dev/sql", json!({"input":input,"mode":mode}));
        let out = v["output"].as_str().expect("SQL");
        for token in [
            "'it''s from'",
            r#""order""#,
            "`where`",
            "-- join 'x'\n",
            "/* order by */",
            "LEFT OUTER JOIN",
            "GROUP BY",
            "ORDER BY",
        ] {
            assert!(out.contains(token), "{out}")
        }
        if mode == "format" {
            assert!(out.starts_with("WITH a AS (\n  SELECT"));
            assert!(out.contains("),\nb AS ("));
            assert!(out.contains("CASE\n  WHEN x THEN `where`\n  ELSE 'end'\nEND"));
        }
    }
}

#[test]
fn cron_validation_and_seconds() {
    let s = Server::start();
    let err = s.call("dev/cron", json!({"input":"0 0 31 2 *"}), 400);
    assert!(err["error"]
        .as_str()
        .expect("cron diagnostic")
        .contains("no matching calendar date"));
    for expr in [
        "*/0 * * * *",
        "1,,2 * * * *",
        "0 10-5 * * *",
        "60 * * * * *",
        "0 0 * * MON/0",
    ] {
        s.call("dev/cron", json!({"input":expr}), 400);
    }
    let v = s.post("dev/cron", json!({"input":"*/15 * * * * *"}));
    assert!(v["summary"]
        .as_str()
        .expect("summary")
        .contains("every 15 seconds"));
    let times: Vec<jiff::Timestamp> = v["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|r| r["utc"].as_str().expect("UTC").parse().expect("timestamp"))
        .collect();
    assert_eq!(times.len(), 10);
    assert!(times
        .windows(2)
        .all(|w| w[1].as_second() - w[0].as_second() == 15));
}

#[test]
fn identifiers_and_unions() {
    let s = Server::start();
    let input = json!({"class":true,"type":"a","first":{"item":{}},"second":{"item":{}},"values":[null,1,"a"],"empty":[],"maybe":[null,true],"self":{}});
    let v = s.post("dev/json-types", json!({"input":input.to_string()}));
    for (lang, parts) in [
        (
            "typescript",
            [
                "\"class\": boolean",
                "Array<number | string | null>",
                "interface Item2",
                "Array<unknown>",
            ],
        ),
        (
            "rust",
            [
                "pub type_: String",
                "Vec<Option<bool>>",
                "struct Item2",
                "Vec<serde_json::Value>",
            ],
        ),
        ("go", ["Class", "[]*bool", "type Item2 struct", "[]any"]),
        (
            "python",
            [
                "class_: bool",
                "list[Optional[bool]]",
                "class Item2:",
                "list[Any]",
            ],
        ),
    ] {
        for part in parts {
            assert!(
                v[lang].as_str().expect("code").contains(part),
                "{part} in {}",
                v[lang]
            );
        }
    }
}

#[test]
fn safe_preview_and_unicode() {
    let s = Server::start();
    let v=s.post("dev/markdown",json!({"input":"<script>alert(1)</script> <img src=x onerror=alert(2)> [x](JaVaScRiPt:alert) [y](data:text/html,abc) [ok](https://example.com)"}));
    let html = v["html"].as_str().expect("preview").to_lowercase();
    for bad in ["<script", "<img", "onerror=", "javascript:", "data:"] {
        assert!(!html.contains(bad), "{html}")
    }
    assert!(html.contains("href=\"https://example.com\""));
    let word = "Cafe\u{301}";
    assert_eq!(
        s.post("dev/text", json!({"mode":"title","input":word}))["output"],
        word
    );
    assert_eq!(
        s.post("dev/diff", json!({"input":"👩‍💻\n旧","other":"👩‍💻\n新"}))["output"],
        "  👩‍💻\n- 旧\n+ 新"
    );
}

#[test]
fn finite_math() {
    let s = Server::start();
    for input in [
        "1/0",
        "2%0",
        "1e999",
        "NaN",
        "Infinity",
        "sqrt(-1)",
        "10^1000",
        "1e308*1e308",
        "ln(0)",
        "1+💥",
    ] {
        s.call("dev/math", json!({"mode":"expr","input":input}), 400);
    }
    s.call(
        "dev/units",
        json!({"category":"length","from":"km","to":"mm","value":1e308}),
        400,
    );
}

#[test]
fn json_http_errors() -> std::io::Result<()> {
    let s = Server::start();
    let route = "POST /api/dev/text";
    let headers = format!(
        "{}Content-Type: application/json; charset=UTF-8\r\n",
        s.auth
    );
    for body in ["{", "{}{}", "[]"] {
        s.request(route, &headers, body, 400);
    }
    for ct in [
        "text/plain",
        "application/json; charset=latin1",
        "application/json\r\nContent-Type: application/json",
    ] {
        s.request(
            route,
            &format!("{}Content-Type: {ct}\r\n", s.auth),
            "{}",
            415,
        );
    }
    s.request(route, &headers, &" ".repeat(524289), 413);
    for (framing, body, status) in [
        ("Content-Length: 524289", Vec::new(), 413),
        ("Content-Length: 13", b"{\"input\":\"\xff\"}".to_vec(), 400),
        (
            "Transfer-Encoding: chunked",
            format!("80001\r\n{}\r\n0\r\n\r\n", " ".repeat(524289)).into_bytes(),
            413,
        ),
    ] {
        let mut stream = s.connect();
        write!(
            stream,
            "{route} HTTP/1.1\r\nHost: {}\r\n{headers}Connection: close\r\n{framing}\r\n\r\n",
            s.host
        )?;
        stream.write_all(&body)?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "{response}"
        );
    }
    s.request(route, &headers, "{}", 200);
    Ok(())
}
