mod common;
use common::Server;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Write},
};

// API rows from routes-f586a18.csv, retaining method, path, size and admission.
const INVENTORY: &str = include_str!("fixtures/api-f586a18.csv");
#[test]
fn all_main_api_routes() {
    let s = Server::start();
    let mut seen = HashSet::new();
    for row in INVENTORY.lines() {
        let mut fields = row.split(',');
        let method = fields.next().unwrap();
        let path = fields.next().unwrap();
        assert!(matches!(method, "GET" | "POST") && seen.insert((method, path)));
        // Malformed bodies keep operations such as memory cleanup from executing.
        let raw = s.exchange(
            &format!("{method} {path}"),
            &s.auth,
            if method == "GET" { "" } else { "{" },
        );
        let status = raw.split_whitespace().nth(1).unwrap();
        assert!(
            matches!(status, "200" | "400" | "401" | "409" | "415" | "422"),
            "{method} {path}: {raw}"
        );
    }
    assert_eq!(seen.len(), 114);
}
#[test]
fn methods_and_strict_json() {
    let s = Server::start();
    let mut count = 0;
    for line in INVENTORY.lines() {
        let mut f = line.split(',');
        let method = f.next().unwrap();
        let p = f.next().unwrap();
        if method != "POST"
            || !(p.starts_with("/api/dev/") && p != "/api/dev/cidr"
                || matches!(
                    p,
                    "/api/convert/qr"
                        | "/api/convert/svg"
                        | "/api/convert/xml"
                        | "/api/convert/jsx"
                        | "/api/convert/css"
                ))
        {
            continue;
        }
        count += 1;
        s.request(&format!("PUT {p}"), &s.auth, "", 405);
        if p != "/api/dev/units" {
            s.request(&format!("GET {p}"), &s.auth, "", 405);
        }
        for bad in ["null", "[]", "{}{}", "{\"unexpected\":null}"] {
            let result = s.request(&format!("POST {p}"), &s.auth, bad, 400);
            assert!(
                result.contains("invalid or oversized JSON request"),
                "{p}: {result}"
            )
        }
    }
    assert_eq!(count, 33);
    for (p, q) in [
        ("dev/units", json!({"value":"1"})),
        ("dev/math", json!({"months":2.1})),
        ("dev/template", json!({"strict":1})),
        ("dev/gitignore", json!({"presets":[1]})),
        ("convert/qr", json!({"hidden":"true"})),
        ("dev/nginx", json!({"security_headers":1})),
    ] {
        assert_eq!(
            s.call(p, q, 400)["error"],
            "invalid or oversized JSON request"
        )
    }
    for (p, size, input) in [
        ("dev/text", 524288, "x"),
        ("dev/json", 6291456, "[]"),
        ("dev/csv-explore", 4194304, "x"),
    ] {
        let mut body = json!({"input":input}).to_string();
        body.push_str(&" ".repeat(size - body.len()));
        let route = format!("POST /api/{p}");
        s.request(&route, &s.auth, &body, 200);
        body.push(' ');
        s.request(&route, &s.auth, &body, 400);
    }
}
#[test]
fn shared_admission() {
    let s = Server::start();
    let mut held = vec![];
    for _ in 0..4 {
        let mut c = s.connect();
        write!(c,"POST /api/dev/json HTTP/1.1\r\nHost: {}\r\n{}Expect: 100-continue\r\nContent-Length: 2\r\n\r\n",s.host,s.auth).unwrap();
        let mut line = String::new();
        BufReader::new(&c).read_line(&mut line).unwrap();
        assert!(line.starts_with("HTTP/1.1 100 "));
        held.push(c)
    }
    let mut n = 0;
    for line in INVENTORY.lines().filter(|s| s.ends_with(",general/4")) {
        let p = line.split(',').nth(1).unwrap();
        if p.starts_with("/api/dev/") || p == "/api/convert/svg" {
            s.request(&format!("POST {p}"), &s.auth, "{}", 429);
            n += 1
        }
    }
    assert_eq!(n, 11);
    assert_eq!(
        s.post("dev/json-query", json!({"input":"[]","path":"$"}))["count"],
        1
    );
}
#[test]
fn converters() {
    let s = Server::start();
    let qr = s.post(
        "convert/qr",
        json!({"mode":"wifi","ssid":"a;b","hidden":true,"security":"nopass"}),
    );
    assert_eq!(qr["payload"], r"WIFI:T:nopass;S:a\;b;H:true;;");
    assert!(qr["png"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,iVBOR"));
    assert!(qr["svg"].as_str().unwrap().contains("<svg"));
    let svg=s.post("convert/svg",json!({"input":r#"<svg onload="x"><script>x</script><g/><rect width="2.347" href="Java&#x9;Script:x"/></svg>"#,"precision":2}));
    assert_eq!(svg["output"], r#"<svg><rect width="2.35"/></svg>"#);
    assert_eq!(svg["findings"].as_array().unwrap().len(), 3);
    let xml = s.post(
        "convert/xml",
        json!({"input":"<a><p>Hi <b>there</b>!</p></a>"}),
    );
    assert_eq!(xml["output"], "<a>\n  <p>Hi <b>there</b>!</p>\n</a>");
    let xml = s.post(
        "convert/xml",
        json!({"input":"<a>\n<b></a>","mode":"validate"}),
    );
    assert_eq!(
        (xml["valid"].as_bool(), xml["column"].as_i64()),
        (Some(false), Some(8))
    );
    assert_eq!(
        s.post("convert/jsx", json!({"input":"<input class='x' readonly>"}))["output"],
        r#"<input className="x" readOnly />"#
    );
    assert_eq!(
        s.post(
            "convert/css",
            json!({"input":"a:hover { color: red; }","mode":"minify"})
        )["output"],
        "a:hover{color:red;}"
    );
}
#[test]
fn structured_data() {
    let s = Server::start();
    assert_eq!(
        s.post(
            "dev/json",
            json!({"mode":"minify","input":r#"{ "z": 1.00, "a": true }"#})
        )["output"],
        r#"{"z":1.00,"a":true}"#
    );
    let input = r#"[{"id":9007199254740993,"ok":true},{"id":2.5}]"#;
    assert_eq!(
        s.post("dev/json-query", json!({"input":input,"path":"$..id"}))["matches"][0]["formatted"],
        "9007199254740993"
    );
    assert_eq!(
        s.post("dev/json-diff", json!({"input":"[1,null]","other":"[2]"}))["summary"],
        json!({"added":0,"removed":1,"changed":1})
    );
    let schema = s.post("dev/json-schema", json!({"mode":"infer","input":input}));
    assert_eq!(schema["schema"]["items"]["required"], json!(["id"]));
    for rule in [
        schema["schema"].clone(),
        json!(schema["schema"].to_string()),
    ] {
        assert_eq!(
            s.post(
                "dev/json-schema",
                json!({"mode":"validate","input":"[{}]","schema":rule})
            )["errors"],
            json!(["$[0].id: required"])
        );
    }
    let types = s.post("dev/json-types", json!({"input":input}));
    for (lang, needle) in [
        ("rust", "Option<bool>"),
        ("go", "*bool"),
        ("typescript", "ok?: boolean"),
        ("python", "Optional[bool]"),
    ] {
        assert!(types[lang].as_str().unwrap().contains(needle))
    }
    let csv=s.post("dev/csv-explore",json!({"input":"group;score\nA;10\nb;2\na;3\nA;\n","search":"a","search_column":"group","sort_column":"score","order":"desc","export":"csv"}));
    assert_eq!(csv["stats"][1]["mean"], 6.5);
    assert_eq!(csv["export"], "group,score\nA,10\na,3\nA,\n");
}
#[test]
fn developer_tools() {
    let s = Server::start();
    let signed = s.post(
        "dev/jwt",
        json!({"mode":"sign","secret":"key","algorithm":"HS384","payload":{"exp":1}}),
    );
    let read = s.post("dev/jwt", json!({"input":signed["token"],"secret":"key"}));
    assert_eq!(read["signature"], "verified");
    assert_eq!(read["expiry"], "expired");
    assert_eq!(
        s.post("dev/hash", json!({"data":"YWJj","expected":"352441C2"}))["match"],
        true
    );
    assert_eq!(
        s.post("dev/time", json!({"input":"1704067200123"}))["utc"],
        "2024-01-01T00:00:00.123Z"
    );
    let zones = s.post(
        "dev/timezones",
        json!({"input":"1719835200","other":"1719835200000"}),
    );
    assert_eq!(zones["zones"][6]["offset"], "-04:00");
    assert_eq!(zones["diff"]["seconds"].as_f64(), Some(0.));
    assert_eq!(
        s.post("dev/diff", json!({"input":"a\r\nb","other":"a\nc"}))["output"],
        "  a\n- b\n+ c"
    );
    let cron = s.post("dev/cron", json!({"input":"@hourly"}));
    assert_eq!(cron["runs"].as_array().unwrap().len(), 10);
    assert_eq!(cron["summary"], "At the start of every hour (UTC)");
    assert_eq!(
        s.post("dev/color", json!({"input":"#000"}))["AAA normal"],
        true
    );
    let ids = s.post("dev/secrets", json!({"mode":"uuidv7","count":10}));
    let ids = ids["values"].as_array().unwrap();
    assert_eq!(ids.len(), 10);
    assert!(ids.windows(2).all(|v| v[0].as_str() < v[1].as_str()));
    assert_eq!(
        s.post(
            "dev/ascii",
            json!({"input":"x y","mode":"escape","format":"url"})
        )["output"],
        "x+y"
    );
}
#[test]
fn code_and_text() {
    let s = Server::start();
    let curl = s.post(
        "dev/curl",
        json!({"input":"curl -XPUT -u u:p https://example.org"}),
    );
    for k in ["go", "python", "javascript", "powershell"] {
        assert!(curl[k].as_str().unwrap().contains("Basic dTpw"))
    }
    assert_eq!(
        s.post(
            "dev/sql",
            json!({"input":"select count(*) from x where a=1"})
        )["output"],
        "SELECT COUNT(*)\nFROM x\nWHERE a = 1"
    );
    assert_eq!(
        s.post(
            "dev/markdown",
            json!({"input":"<script> [bad](javascript:alert) **x**"})
        )["html"],
        "<p>&lt;script&gt; bad <strong>x</strong></p>"
    );
    assert_eq!(
        s.post("dev/text", json!({"mode":"base","input":"ff","base":16}))["decimal"],
        "255"
    );
    let env = s.post(
        "dev/env-diff",
        json!({"input":"A=secret","other":"A=changed\nB=1"}),
    );
    assert_eq!(env["output"], "A=REDACTED\nB=REDACTED\n");
    assert_eq!(env["changed"], json!(["A"]));
    let docker = s.post(
        "dev/docker-compose",
        json!({"input":"docker run --rm -v cache:/data alpine echo '$X'"}),
    );
    assert_eq!(docker["warnings"], json!(["Unmapped flag --rm"]));
    assert!(docker["output"].as_str().unwrap().contains("$$X"));
    assert_eq!(
        s.post("dev/mock", json!({"mode":"slug","input":"Hi, World!"}))["output"],
        "hi-world"
    );
    assert_eq!(
        s.post("dev/gitignore", json!({"presets":["rust","rust"]}))["output"],
        "# rust\ntarget/\n**/*.rs.bk\n"
    );
    let nginx = s.post(
        "dev/nginx",
        json!({"domain":"example.org","mode":"proxy","upstream":"[::1]:3000","tls":true}),
    );
    assert!(nginx["output"]
        .as_str()
        .unwrap()
        .contains("proxy_pass http://[::1]:3000;"));
    assert_eq!(
        s.post(
            "dev/template",
            json!({"template":"{{X}} {{missing}}","data":"export X='a=b'"})
        )["output"],
        "a=b {{missing}}"
    );
}
#[test]
fn calculators() {
    let s = Server::start();
    let units: Value =
        serde_json::from_str(&s.request("GET /api/dev/units", &s.auth, "", 200)).unwrap();
    assert_eq!(units.as_object().unwrap().len(), 10);
    assert_eq!(units["temperature"], json!(["C", "F", "K"]));
    s.request("HEAD /api/dev/units", &s.auth, "", 200);
    assert_eq!(
        s.post(
            "dev/units",
            json!({"category":"temperature","from":"C","to":"F","value":0})
        )["result"]
            .as_f64(),
        Some(32.)
    );
    assert_eq!(
        s.post("dev/math", json!({"mode":"expr","input":"-2^2 + 2^3^2"}))["result"].as_f64(),
        Some(508.)
    );
    assert_eq!(
        s.post(
            "dev/calc",
            json!({"mode":"bitwise","input":"0xffffffffffffffff"})
        )["signed"],
        "-1"
    );
    assert_eq!(
        s.post("dev/calc", json!({"mode":"float","input":"-1.5"}))["float64"]["hex"],
        "0xBFF8000000000000"
    );
}
