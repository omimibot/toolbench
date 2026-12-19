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
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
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
            "{route}: {head} {data}"
        );
        for h in ["cache-control: no-store","x-content-type-options: nosniff","referrer-policy: no-referrer","content-security-policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'self'"]{assert!(head.contains(h),"{head}")}
        data.to_string()
    }
}
use serde_json::json;
use std::{fs, net::TcpListener};
impl Server {
    fn call(&self, path: &str, data: Value, status: u16) -> Value {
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
    fn post(&self, path: &str, q: Value) -> Value {
        self.call(path, q, 200)
    }
}
#[test]
fn contract() {
    let s = Server::start();
    let paths="probe disk/analyze disk/duplicates disk/rename/preview disk/rename/apply disk/rename/undo dev/cidr system/dns system/mac system/chmod system/search system/manifest system/ip-convert system/http-client ctf/chain ctf/decode ctf/inspect ctf/classic logs/analyze logs/ctf analyze/hex analyze/protobuf analyze/ua analyze/entities security/regex security/regex-test security/archive security/ignore security/x509 security/certgen security/tls-inspect security/http-headers security/keygen security/hmac security/key-inspect";
    assert_eq!(paths.split_whitespace().count(), 35);
    for p in paths.split_whitespace() {
        s.request(&format!("POST /api/{p}"), "", "{}", 403);
        s.request(&format!("GET /api/{p}"), &s.auth, "", 405);
        assert_eq!(
            s.call(p, json!({"unexpected":null}), 400)["error"],
            "invalid or oversized JSON request"
        );
    }
    s.request("GET /api/disk/rename/history", "", "", 403);
    s.request("POST /api/disk/rename/history", &s.auth, "{}", 405);
    for body in [
        "null",
        "[]",
        "{}{}",
        "{\"samples\":false}",
        "{\"steps\":[42]}",
    ] {
        s.request("POST /api/probe", &s.auth, body, 400);
    }
    s.request(
        "POST /api/disk/rename/apply",
        &s.auth,
        &format!("{}{}", " ".repeat(16383), "{}"),
        400,
    );
    assert_eq!(
        s.call(
            "analyze/hex",
            json!({"path":"private-missing-filename"}),
            400
        )["error"],
        "file operation failed"
    );
}
#[test]
fn filesystem_and_journal() {
    let s = Server::start();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["a", "b"] {
        fs::write(root.join(name), "Hi\n Abc").unwrap()
    }
    let q = json!({"path":root});
    assert_eq!(s.post("disk/analyze", q.clone())["bytes"], 14);
    assert_eq!(s.post("disk/duplicates", q)["potential_bytes"], 7);
    let search = s.post(
        "system/search",
        json!({"path":root,"query":"abc","case_insensitive":true}),
    );
    assert_eq!(
        search["matches"][0],
        json!({"file":"a","line":2,"column":2,"snippet":" Abc"})
    );
    let m = s.post("system/manifest", json!({"path":root,"mode":"generate"}));
    assert_eq!(
        s.post(
            "system/manifest",
            json!({"path":root,"mode":"verify","manifest":m["manifest"]})
        )["counts"]["OK"],
        2
    );
    let history = "disk/rename/history";
    assert_eq!(s.post(history, json!({})), json!({"available":false}));
    let preview = s.post(
        "disk/rename/preview",
        json!({"path":root,"template":"{n:03}-{name}{ext}"}),
    );
    assert_eq!(preview["ready"], true);
    let apply = json!({"preview":preview["preview"]});
    assert_eq!(s.post("disk/rename/apply", apply.clone())["applied"], true);
    s.call("disk/rename/apply", apply, 400);
    assert!(root.join("001-a").is_file());
    let mut config = s._config.path().to_owned();
    if cfg!(target_os = "macos") {
        config.push("Library/Application Support")
    }
    let path = config.join("toolbench/rename-undo.json");
    let journal: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        journal,
        json!({"root":root,"ready":true,"rows":preview["rows"]})
    );
    assert_eq!(journal["rows"][0].as_object().unwrap().len(), 5);
    assert_eq!(s.post(history, json!({}))["rows"], journal["rows"]);
    assert_eq!(s.post("disk/rename/undo", json!({}))["undone"], true);
    assert!(!path.exists());
    fs::rename(root.join("a"), root.join("go")).unwrap();
    let modified = root
        .join("go")
        .metadata()
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    let go = json!({"root":root,"rows":[{"before":"a","after":"go","dir":false,"size":7,"modified":modified}],"ready":true});
    fs::write(&path, format!("{go}\n")).unwrap();
    assert_eq!(s.post(history, json!({}))["rows"], go["rows"]);
    s.post("disk/rename/undo", json!({}));
    assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "Hi\n Abc");
}
#[test]
fn analysis() {
    let s = Server::start();
    for (path, q, field, want) in [
        (
            "probe",
            json!({"target":"file:.","samples":2}),
            "success_rate",
            json!(1.0),
        ),
        (
            "dev/cidr",
            json!({"Input":"192.168.1.3/24"}),
            "broadcast",
            json!("192.168.1.255"),
        ),
        (
            "system/mac",
            json!({"input":"b827.eb12.3456"}),
            "vendor",
            json!("Raspberry Pi"),
        ),
        (
            "system/chmod",
            json!({"input":"0777","umask":"022"}),
            "effective",
            json!("755"),
        ),
        (
            "system/ip-convert",
            json!({"input":"3232235777"}),
            "canonical",
            json!("192.168.1.1"),
        ),
        (
            "ctf/chain",
            json!({"input":"abc","steps":["b64e"]}),
            "output",
            json!("YWJj"),
        ),
        (
            "ctf/inspect",
            json!({"input":"%PDF flag{abc}"}),
            "magic",
            json!("PDF"),
        ),
        (
            "ctf/classic",
            json!({"input":"SOS","algorithm":"morse"}),
            "output",
            json!("... --- ..."),
        ),
        (
            "logs/analyze",
            json!({"input":"error status=500\ninfo"}),
            "levels",
            json!({"error":1,"info":1}),
        ),
        (
            "logs/ctf",
            json!({"input":"flag%7Bhi%7D"}),
            "flags",
            json!(["flag{hi}"]),
        ),
        (
            "analyze/hex",
            json!({"input":"zaaa","search":"aa","offset":1}),
            "matches",
            json!([1, 2]),
        ),
        (
            "analyze/ua",
            json!({"input":"curl/8.3"}),
            "device_type",
            json!("cli"),
        ),
        (
            "security/regex",
            json!({"input":"(a+)+"}),
            "risk",
            json!(true),
        ),
        (
            "security/regex-test",
            json!({"pattern":"(a)","input":"abc","replacement":"$1$1"}),
            "preview",
            json!("aabc"),
        ),
        (
            "security/ignore",
            json!({"input":"dist/\n!dist/a","target":"dist/a"}),
            "dead_negations",
            json!([".gitignore !dist/a"]),
        ),
        (
            "security/http-headers",
            json!({"mode":"status","input":"404"}),
            "description",
            json!("Not Found"),
        ),
    ] {
        assert_eq!(s.post(path, q)[field], want, "{path}")
    }
    assert_eq!(
        s.post(
            "analyze/entities",
            json!({"input":"user@example.org 127.0.0.1"})
        )["counts"]["emails"],
        1
    );
    assert_eq!(
        s.post("analyze/protobuf", json!({"input":"089601"}))["fields"][0]["uint64"],
        "150"
    );
    assert_eq!(
        s.post("ctf/decode", json!({"input":"YWJj"}))["candidates"]["b64d"],
        "abc"
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    zip.start_file("../secret", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"flag{inside}").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let v = s.post(
        "security/archive",
        json!({"data":data_encoding::BASE64.encode(&bytes)}),
    );
    assert_eq!(v["entries"][0]["warnings"], json!(["unsafe path"]));
    assert_eq!(v["flags"], json!(["flag{inside}"]));
}
#[test]
fn keys() {
    let s = Server::start();
    for mode in ["selfsigned", "csr"] {
        let cert = s.post(
            "security/certgen",
            json!({"common_name":"localhost","sans":"localhost, ::1","mode":mode}),
        );
        let parsed = s.post("security/x509", json!({"input":cert["output"]}));
        assert_eq!(parsed["blocks"][0]["sha256"], cert["sha256"]);
        assert_eq!(parsed["blocks"][0]["ip"], json!(["::1"]));
        let keys = s.post(
            "security/key-inspect",
            json!({"input":cert["private_key"],"other":cert["output"]}),
        );
        assert_eq!(keys["match"], true);
    }
    let keys = s.post("security/keygen", json!({"algorithm":"p256"}));
    let mut q = json!({"key":keys["private_pem"],"message":"data"});
    q["expected"] = s.post("security/hmac", q.clone())["base64"].clone();
    assert_eq!(s.post("security/hmac", q)["verified"], true)
}
#[test]
fn network_guards() {
    let s = Server::start();
    s.call("system/dns", json!({"host":"localhost"}), 400);
    for host in [
        "localhost",
        "127.0.0.1",
        "169.254.169.254",
        "example.org/path",
    ] {
        s.call("security/tls-inspect", json!({"host":host}), 400);
    }
    let client = "system/http-client";
    for host in [
        "127.0.0.2",
        "10.0.0.1",
        "169.254.169.254",
        "[::ffff:127.0.0.1]",
    ] {
        s.call(
            client,
            json!({"url":format!("http://{host}"),"method":"GET","allow_loopback":true}),
            400,
        );
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let mut q = json!({"url":format!("http://{addr}/"),"method":"GET"});
    s.call(client, q.clone(), 400);
    q["allow_loopback"] = json!(true);
    let worker = std::thread::spawn(move || {
        for response in [
            "302 Found\r\nLocation: http://169.254.169.254/\r\nContent-Length: 0\r\n\r\n",
            "200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}",
        ] {
            let (mut c, _) = server.accept().unwrap();
            let mut buf = [0; 1024];
            assert!(c.read(&mut buf).unwrap() > 0);
            write!(c, "HTTP/1.1 {response}").unwrap();
        }
    });
    assert_eq!(s.post(client, q.clone())["status"], 302);
    assert_eq!(s.post(client, q)["body"], "{\n  \"ok\": true\n}");
    worker.join().unwrap()
}

#[test]
fn admission_before_body() {
    let s = Server::start();
    let mut held = vec![];
    for _ in 0..4 {
        let mut c = s.connect();
        write!(c,"POST /api/probe HTTP/1.1\r\nHost: {}\r\n{}Expect: 100-continue\r\nContent-Length: 2\r\n\r\n",s.host,s.auth).unwrap();
        let mut line = String::new();
        BufReader::new(&c).read_line(&mut line).unwrap();
        assert!(line.starts_with("HTTP/1.1 100 "), "{line}");
        held.push(c)
    }
    assert_eq!(
        s.call("dev/cidr", json!({"input":"::/0"}), 429)["error"],
        "busy"
    );
    assert_eq!(
        s.post("system/chmod", json!({"input":"755"}))["symbolic"],
        "rwxr-xr-x"
    );
    s.request("POST /api/memory/clean", &s.auth, "{}", 429);
    drop(held);
}

#[test]
fn gzip_response_limit() {
    let s = Server::start();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        loop {
            line.clear();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&vec![b'x'; (2 << 20) + 1]).unwrap();
        let body = gz.finish().unwrap();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(&body).unwrap();
    });
    let v = s.call(
        "system/http-client",
        json!({"method":"GET","url":format!("http://{addr}/"),"allow_loopback":true}),
        400,
    );
    assert_eq!(v["error"], "response exceeds 2 MiB");
    worker.join().unwrap();
}
