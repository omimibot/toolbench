use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};
const BIN: &str = env!("CARGO_BIN_EXE_toolbench");

pub struct Server {
    pub child: Child,
    pub host: String,
    pub auth: String,
    pub _config: tempfile::TempDir,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    pub fn start() -> Self {
        let config = tempfile::tempdir().unwrap();
        let mut child = Command::new(BIN)
            .args(["--no-open", "--port", "0"])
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
    pub fn connect(&self) -> TcpStream {
        let s = TcpStream::connect(&self.host).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        s
    }
    pub fn exchange(&self, route: &str, headers: &str, body: &str) -> String {
        self.exchange_with_host(&self.host, route, headers, body)
    }
    pub fn exchange_with_host(&self, host: &str, route: &str, headers: &str, body: &str) -> String {
        String::from_utf8(exchange_bytes(self.connect(), host, route, headers, body)).unwrap()
    }
    pub fn request(&self, route: &str, headers: &str, body: &str, status: u16) -> String {
        let response = self.exchange(route, headers, body);
        let (head, data) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "{route}: {head} {data}"
        );
        for header in [
            "cache-control: no-store",
            "x-content-type-options: nosniff",
            "referrer-policy: no-referrer",
            concat!(
                "content-security-policy: default-src 'self'; script-src 'self'; ",
                "style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; ",
                "object-src 'none'; frame-src 'none'; frame-ancestors 'none'; ",
                "base-uri 'none'; form-action 'none'; worker-src 'self'"
            ),
        ] {
            assert!(head.lines().any(|line| line == header), "{head}");
        }
        data.to_string()
    }
}

impl Server {
    pub fn call(&self, path: &str, data: Value, status: u16) -> Value {
        let method = if path.ends_with("history") {
            "GET"
        } else {
            "POST"
        };
        let raw = self.request(
            &format!("{method} /api/{path}"),
            &self.auth,
            &data.to_string(),
            status,
        );
        serde_json::from_str(&raw).unwrap()
    }
    pub fn post(&self, path: &str, q: Value) -> Value {
        self.call(path, q, 200)
    }
}

pub fn exchange_bytes(
    mut s: TcpStream,
    host: &str,
    route: &str,
    headers: &str,
    body: &str,
) -> Vec<u8> {
    write!(s,"{route} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    let mut response = Vec::new();
    s.read_to_end(&mut response).unwrap();
    response
}
