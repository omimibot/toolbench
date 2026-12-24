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
    server.request(route, &server.auth.repeat(2), "", 403);
    server.request("GET /api/../system", &server.auth, "", 404);
    server.request("GET /api/%2e%2e/system", &server.auth, "", 404);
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

fn get(s: &Server, path: &str, auth: &str) -> Value {
    serde_json::from_str(&s.request(&format!("GET /api/{path}"), auth, "", 200)).unwrap()
}

#[test]
fn vault_lifecycle() {
    let s = Server::start();
    let password = json!({"password":"local-test"});
    s.post("vault/init", password.clone());
    let unlock = || {
        let v = s.post("vault/unlock", password.clone());
        format!(
            "{}X-Vault-Session: {}\r\n",
            s.auth,
            v["session"].as_str().unwrap()
        )
    };
    let auth = unlock();
    let post = |path: &str, q: Value| -> Value {
        serde_json::from_str(&s.request(
            &format!("POST /api/vault/{path}"),
            &auth,
            &q.to_string(),
            200,
        ))
        .unwrap()
    };
    for uri in [
        "otpauth://totp/demo?secret=MZXW6",
        "steam://demo?shared_secret=MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=",
        "otpauth://hotp/demo?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=0",
    ] {
        assert_eq!(post("accounts", json!({"uri":uri}))["added"], 1);
    }
    let codes = get(&s, "vault/codes", &auth);
    let a = codes["accounts"].as_array().unwrap();
    assert_eq!(a.len(), 3);
    assert_eq!(a[0]["code"].as_str().unwrap().len(), 6);
    assert_eq!(a[1]["code"].as_str().unwrap().len(), 5);
    assert!(a[2].get("code").is_none());
    assert_eq!(
        post("hotp/next", json!({"id":a[2]["id"]}))["code"],
        "755224"
    );
    let export = post("export/uri", json!({"id":a[1]["id"]}));
    assert_eq!(
        toolbench::auth2fa::parse(export["uri"].as_str().unwrap())
            .unwrap()
            .kind,
        "steam"
    );
    let batch = post("export/migration", json!({"ids":[a[0]["id"],a[2]["id"]]}));
    let restored = toolbench::auth2fa::preview(batch["uri"].as_str().unwrap()).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[1].counter, 1);
    post("lock", json!({}));
    s.request("GET /api/vault/codes", &auth, "", 401);
    let new_auth = unlock();
    s.request("GET /api/vault/codes", &auth, "", 401);
    assert_eq!(
        get(&s, "vault/codes", &new_auth)["accounts"][2]["counter"],
        "1"
    );
}

#[test]
fn links_batch_and_blocked_inspection() {
    let s = Server::start();
    // The workspace sends each nonempty line to parse independently.
    let clean = |input: &str| s.post("links/parse", json!({"input":input}));
    let single = clean("https://youtu.be/dQw4w9WgXcQ?si=tracking");
    assert_eq!(single["cleaned"], "https://youtu.be/dQw4w9WgXcQ");
    let batch = "https://example.com/a?utm_campaign=x&k=1\nhttps://example.org/b?fbclid=test#c";
    let out: Vec<_> = batch
        .lines()
        .map(|line| clean(line)["cleaned"].clone())
        .collect();
    assert_eq!(
        out,
        ["https://example.com/a?k=1", "https://example.org/b#c"]
    );
    for url in [
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://169.254.169.254/",
    ] {
        assert_eq!(
            s.call("links/inspect", json!({"url":url}), 400)["error"],
            toolbench::safehttp::INVALID
        );
    }
}

#[test]
fn studio_exif_pdf_roundtrip_and_csv() {
    use data_encoding::BASE64;

    let s = Server::start();
    let mut jpg = toolbench::convert::encode(&image::RgbaImage::new(32, 16), "jpeg", 95).unwrap();
    // EXIF orientation 6 rotates the landscape pixels clockwise.
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    jpg.splice(2..2, exif.iter().copied());
    let body = json!({"images":[BASE64.encode(&jpg)],"page_size":"fit","margin_pt":10}).to_string();
    let raw = common::exchange_bytes(
        s.connect(),
        &s.host,
        "POST /api/convert/pdf",
        &s.auth,
        &body,
    );
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let headers = std::str::from_utf8(&raw[..split]).unwrap();
    assert!(
        headers.starts_with("HTTP/1.1 200 ") && headers.contains("content-type: application/pdf")
    );
    let pdf = &raw[split + 4..];
    assert!(String::from_utf8_lossy(pdf).contains("/Width 16 /Height 32"));
    let report = s.post("convert/pdf-inspect", json!({"data":BASE64.encode(pdf)}));
    assert_eq!(report["pages"], 1);
    assert_eq!(report["bytes"], pdf.len());
    let csv = s.post(
        "convert/data",
        json!({"from":"csv","to":"json","input":"name,value\nA,\"one,two\"\n"}),
    );
    let rows: Value = serde_json::from_str(csv["output"].as_str().unwrap()).unwrap();
    assert_eq!(rows, json!([{"name":"A","value":"one,two"}]));
}

#[test]
fn memory_preview_and_persisted_bounds() {
    let s = Server::start();
    let status = || get(&s, "memory/status", &s.auth);
    assert_eq!(status()["stats"]["running"], true);
    let preview = s.post(
        "memory/clean",
        json!({"dry_run":true,"drop_caches":true,"clean_temp":false}),
    );
    let result = &preview["result"];
    assert_eq!(result["dry_run"], true);
    assert_eq!(result["caches_dropped"], false);
    assert_eq!(result["reclaimed_bytes"], 0);
    assert!(result["preview"].is_object());
    assert_eq!(preview["status"]["stats"]["total_runs"], 0);
    #[cfg(target_os = "linux")]
    if preview["status"]["snapshot"]["capabilities"]["can_drop_caches"] == false {
        assert!(result["notes"].to_string().contains("root"));
    }
    let fixture: Value = serde_json::from_str(include_str!("fixtures/memory-policy.json")).unwrap();
    assert_eq!(s.post("memory/policy", fixture.clone())["policy"], fixture);
    let file = s._config.path().join("toolbench/memory-policy.json");
    for (field, min, max) in [
        ("interval_minutes", 1, 1440),
        ("threshold_percent", 50, 95),
        ("poll_seconds", 5, 300),
        ("cooldown_seconds", 15, 3600),
    ] {
        for n in [min - 1, max + 1] {
            let err = s.call("memory/policy", json!({(field):n}), 400);
            assert!(err["error"].as_str().unwrap().contains(field));
        }
    }
    assert_eq!(status()["policy"], fixture);
    assert_eq!(
        std::fs::read(file).unwrap(),
        include_bytes!("fixtures/memory-policy.json")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn signals_wake_sleeping_scheduler() {
    use std::time::{Duration, Instant};
    for signal in ["-INT", "-TERM"] {
        let mut s = Server::start();
        s.post(
            "memory/policy",
            json!({"enabled":true,"mode":"interval","poll_seconds":300}),
        );
        assert!(std::process::Command::new("kill")
            .arg(signal)
            .arg(s.child.id().to_string())
            .status()
            .unwrap()
            .success());
        let start = Instant::now();
        loop {
            if let Some(status) = s.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn paired_range_download_and_stop() {
    use std::{net::TcpStream, time::Duration};
    let s = Server::start();
    s.request(
        "POST /api/share/stage",
        &format!("{}X-File-Name: sample.txt\r\n", s.auth),
        "abc",
        200,
    );
    s.post("share/start", json!({"interface":"127.0.0.1"}));
    let state = get(&s, "share/status", &s.auth);
    let url = state["URLs"][0].as_str().unwrap();
    let host = url.strip_prefix("http://").unwrap();
    let send = |route: &str, headers: &str, body: &str| {
        let conn = TcpStream::connect(host).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        String::from_utf8(common::exchange_bytes(
            conn,
            host,
            route,
            &format!("Origin: {url}\r\n{headers}"),
            body,
        ))
        .unwrap()
    };
    let pair = send("POST /pair", "", &json!({"pin":state["PIN"]}).to_string());
    let session: Value = serde_json::from_str(pair.split_once("\r\n\r\n").unwrap().1).unwrap();
    let token = session["token"].as_str().unwrap();
    let id = state["Files"][0]["ID"].as_str().unwrap();
    let raw = send(
        &format!("GET /files/{id}"),
        &format!("X-Share-Token: {token}\r\nRange: bytes=0-1\r\n"),
        "",
    );
    let (headers, body) = raw.split_once("\r\n\r\n").unwrap();
    let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(headers.starts_with("HTTP/1.1 206 "));
    assert!(headers.contains("content-range: bytes 0-1/3"));
    assert!(headers.contains(&format!("etag: \"{digest}\"")));
    assert!(headers.contains(&format!("x-content-sha256: {digest}")));
    assert_eq!(body, "ab");
    s.post("share/stop", json!({}));
    assert_eq!(get(&s, "share/status", &s.auth)["Active"], false);
    assert!(TcpStream::connect(host).is_err());
}
