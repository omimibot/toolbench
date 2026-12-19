use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};
const BIN: &str = env!("CARGO_BIN_EXE_toolbench");

struct Server {
    child: Child,
    host: String,
    auth: String,
    _config: tempfile::TempDir,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start() -> Self {
        let config = tempfile::tempdir().unwrap();
        let mut child = Command::new(BIN)
            .args(["--no-open", "--addr", "127.0.0.1:0"])
            .env("XDG_CONFIG_HOME", config.path())
            .env("AppData", config.path())
            .env("HOME", config.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        let mut s = Self {
            child,
            host: url.trim().strip_prefix("http://").unwrap().to_owned(),
            auth: String::new(),
            _config: config,
        };
        let page = s.request("GET /", "", "", 200);
        let token = page
            .split_once("toolbench-token\" content=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        assert_eq!(token.len(), 64);
        s.auth = format!("X-Toolbench-Token: {token}\r\n");
        s
    }
    fn connect(&self) -> TcpStream {
        let s = TcpStream::connect(&self.host).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    }
    fn request(&self, route: &str, headers: &str, body: &str, status: u16) -> String {
        let mut s = self.connect();
        write!(s,"{route} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",self.host,body.len()).unwrap();
        let mut response = String::new();
        s.read_to_string(&mut response).unwrap();
        let (head, data) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "{route}: {head}"
        );
        for h in ["cache-control: no-store","x-content-type-options: nosniff","referrer-policy: no-referrer","content-security-policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'self'"]{assert!(head.contains(h),"{head}")}
        data.to_string()
    }
}
#[test]
fn assets_and_request_guards() {
    let s = Server::start();
    assert_eq!(toolbench::server::assets::WEB.len(), 18);
    assert_eq!(toolbench::server::assets::LAN.len(), 3);
    for a in toolbench::server::assets::WEB {
        if a.route != "/" {
            assert_eq!(s.request(&format!("GET {}", a.route), "", "", 200), a.body)
        }
    }
    assert!(s.request("HEAD /", "", "", 200).is_empty());
    for p in [
        "/index.html",
        "/client.js",
        "/js//app.js",
        "/js/../js/app.js",
        "/%6as/app.js",
        "/js/app.js/",
        "/js%2fapp.js",
    ] {
        s.request(&format!("GET {p}"), "", "", 404);
    }
    let origin = format!("Origin: http://{}\r\n", s.host);
    s.request("GET /", &origin, "", 200);
    for h in [
        "Sec-Fetch-Site: cross-site\r\n",
        "Origin: null\r\n",
        &origin.repeat(2),
        "Host: evil\r\n",
    ] {
        s.request("GET /", h, "", 403);
    }
    for h in ["", "X-Toolbench-Token: invalid\r\n", &s.auth.repeat(2)] {
        s.request("GET /api/system", h, "", 403);
    }
    s.request("GET /api/memory/clean", &s.auth, "", 405);
    for endpoint in ["system", "ports", "memory/status"] {
        let data = s.request(&format!("GET /api/{endpoint}"), &s.auth, "", 200);
        let v: Value = serde_json::from_str(&data).unwrap();
        match endpoint {
            "system" => assert!(v["go"].as_str().unwrap().starts_with("rustc ")),
            "ports" => assert!(v["ports"].is_array()),
            _ => assert!(v["snapshot"]["top_processes"].is_array()),
        }
    }
}
#[test]
fn strict_json_and_partial_policy() {
    let s = Server::start();
    let route = "POST /api/memory/policy";
    for body in [
        "null",
        "{} []",
        "[]",
        r#"{"bad":1}"#,
        r#"{"enabled":"true"}"#,
        r#"{"poll_seconds":1}"#,
    ] {
        s.request(route, &s.auth, body, 400);
    }
    s.request(route, &s.auth, r#"{"THRESHOLD_PERCENT":85}"#, 200);
    let v: Value = serde_json::from_str(&s.request(
        route,
        &s.auth,
        r#"{"MODE":"interval","Mode":"both"}"#,
        200,
    ))
    .unwrap();
    assert_eq!(v["policy"]["mode"], "both");
    assert_eq!(v["policy"]["threshold_percent"], 85.);
    let v: Value = serde_json::from_str(&s.request(
        "POST /api/memory/clean",
        &s.auth,
        r#"{"DRY_RUN":true}"#,
        200,
    ))
    .unwrap();
    assert_eq!(v["result"]["trigger"], "dry_run");
    let mut body = "{}".to_owned() + &" ".repeat((1 << 20) - 2);
    s.request(route, &s.auth, &body, 200);
    body.push(' ');
    s.request(route, &s.auth, &body, 400);
}
#[test]
fn cleanup_slots_acquired_before_reading_body() {
    let s = Server::start();
    let mut held = vec![];
    for _ in 0..4 {
        let mut c = s.connect();
        write!(c,"POST /api/memory/clean HTTP/1.1\r\nHost: {}\r\n{}Expect: 100-continue\r\nContent-Length: 16\r\n\r\n",s.host,s.auth).unwrap();
        let mut interim = [0; 25];
        c.read_exact(&mut interim).unwrap();
        assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
        held.push(c);
    }
    assert!(s
        .request("POST /api/memory/clean", &s.auth, "{}", 429)
        .contains("busy"));
}
#[test]
fn cli_exit_codes_and_inventory() {
    for (arg, code) in [
        ("--help", 0),
        ("--version", 0),
        ("--bad", 2),
        ("--mem-interval=1441", 2),
        ("--mem-threshold=49", 2),
        ("--pin-window=", 1),
        ("--addr=0.0.0.0:0", 1),
    ] {
        assert_eq!(
            Command::new(BIN).arg(arg).output().unwrap().status.code(),
            Some(code)
        );
    }
    let out = Command::new(BIN).arg("--list-tools").output().unwrap();
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("json-schema"));
    let out = Command::new(BIN)
        .args(["--clean-now", "--dry-run"])
        .env("XDG_CONFIG_HOME", tempfile::tempdir().unwrap().path())
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["dry_run"], true);
}

#[test]
fn vault_and_links_request_guards() {
    let s = Server::start();
    for path in ["vault/status", "links/media/status"] {
        s.request(&format!("GET /api/{path}"), "", "", 403);
    }
    s.request("GET /api/vault/status?x=1", &s.auth, "", 400);
    s.request(
        "GET /api/vault/status",
        &format!("{}X-Vault-Session: a\r\nX-Vault-Session: b\r\n", s.auth),
        "",
        400,
    );
    s.request("GET /api/vault/codes", &s.auth, "", 401);
    s.request(
        "POST /api/links/media/download",
        &s.auth,
        r#"{"url":"https://8.8.8.8","preset":"direct","flags":"--exec"}"#,
        400,
    );
    for path in ["inspect", "media/probe"] {
        s.request(
            &format!("POST /api/links/{path}"),
            &s.auth,
            r#"{"url":"http://127.0.0.1"}"#,
            400,
        );
    }
    for (path, limit) in [
        ("links/parse", 64 << 10),
        ("vault/accounts", 128 << 10),
        ("vault/backup/import", 5 << 20),
    ] {
        let body = format!("{{}}{}", " ".repeat(limit - 1));
        let result = s.request(&format!("POST /api/{path}"), &s.auth, &body, 400);
        assert!(result.contains("invalid or oversized JSON request"));
    }
}
