//! Send raw HTTP so the client cannot normalize traversal paths or rewrite Host.
mod common;

use common::Server;
use serde_json::{json, Value};

#[test]
fn loopback_session_and_request_guards() {
    // start() launches the CLI on 127.0.0.1:0, checks the full CSP and security
    // headers on GET /, and extracts the session token from the HTML meta tag.
    let server = Server::start();
    let root = server.exchange("GET /", "", "");
    let (headers, html) = root.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 200 "));
    assert!(headers
        .lines()
        .any(|h| h == "content-type: text/html; charset=utf-8"));
    let token = server
        .auth
        .trim()
        .strip_prefix("X-Toolbench-Token: ")
        .unwrap();
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(html.contains(&format!(
        r#"<meta name="toolbench-token" content="{token}""#
    )));
    assert!(!html.contains("__TOKEN__"));

    let route = "GET /api/system";
    server.request(route, "", "", 403);
    let wrong = format!("X-Toolbench-Token: {}\r\n", "0".repeat(64));
    server.request(route, &wrong, "", 403);
    let spoofed = server.exchange_with_host("attacker.invalid", route, &server.auth, "");
    assert!(spoofed.starts_with("HTTP/1.1 403 "));
    for header in [
        "Origin: https://attacker.invalid",
        "Sec-Fetch-Site: cross-site",
    ] {
        server.request(route, &format!("{}{header}\r\n", server.auth), "", 403);
    }
    for path in ["/%2e%2e/", "/../etc/passwd", r"/foo\bar"] {
        server.request(&format!("GET {path}"), "", "", 404);
    }
}

#[test]
fn authenticated_core_tools() {
    let server = Server::start();
    let get = |path: &str| {
        let body = server.request(&format!("GET /api/{path}"), &server.auth, "", 200);
        serde_json::from_str::<Value>(&body).unwrap()
    };
    assert!(get("system")["go"].is_string());
    assert!(get("memory/status")["snapshot"].is_object());
    assert!(get("pin/capabilities")["native"].is_boolean());
    assert_eq!(get("vault/status")["state"], "uninitialized");
    assert_eq!(
        server.post("dev/hash", json!({"data":"YWJj"}))["crc32"],
        "352441c2"
    );
    assert_eq!(
        server.post("dev/text", json!({"mode":"base","input":"ff","base":16}))["decimal"],
        "255"
    );
    assert_eq!(
        server.post("dev/json", json!({"mode":"minify","input":"[1, 2]"}))["output"],
        "[1,2]"
    );
    assert_eq!(
        server.post(
            "security/regex-test",
            json!({"pattern":"a","input":"abc","replacement":"z"})
        )["preview"],
        "zbc"
    );
    assert_eq!(
        server.post(
            "convert/data",
            json!({"from":"json","to":"json","input":"true"})
        )["output"],
        "true"
    );
}
