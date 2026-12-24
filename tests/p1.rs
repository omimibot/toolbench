mod common;
use common::Server;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::Duration,
};
use toolbench::auth2fa::{decode_secret, migration_uri, parse, preview};

#[test]
fn steam_inputs_and_normalization() {
    let key = "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA=";
    let file = json!({"account_name":"王 + test","shared_secret":key,"identity_secret":"unused"});
    let a = parse(&file.to_string()).unwrap();
    assert_eq!(a.code(59), "PV9M4");
    assert_eq!(parse(&a.uri()).unwrap().name, "王 + test");
    for uri in [
        format!("steam://{key}?account=demo"),
        format!("steam://demo?shared_secret={key}"),
        "otpauth://totp/Steam:demo?encoder=steam&secret=gezdgnbvgy3tqojq%20gezdgnbvgy3tqojq".into(),
    ] {
        assert_eq!(parse(&uri).unwrap().code(59), "PV9M4");
    }
    let plus = data_encoding::BASE64.encode(&[251; 20]);
    assert_eq!(
        parse(&format!("steam://demo?shared_secret={plus}"))
            .unwrap()
            .secret,
        [251; 20]
    );
    for bad in [
        r#"{"shared_secret":"YQ=="}"#,
        r#"{"shared_secret":null}"#,
        "steam://foo?shared_secret=",
        "steam://foo?shared_secret=!!!!",
        "otpauth://hotp/test?secret=MZXW6&counter=1&encoder=steam",
    ] {
        assert!(parse(bad).is_err());
    }
    assert_eq!(decode_secret(" mZ\tXw\n6=== ", "base32").unwrap(), b"foo");
    assert!(decode_secret("MZXW6==", "base32").is_err());
}
#[test]
fn migration_roundtrip() {
    let a = parse("otpauth://totp/Acme:%E6%9D%8E%2B%2F?secret=MZXW6&digits=8&algorithm=sha512")
        .unwrap();
    let b =
        parse("otpauth://hotp/Work:user?secret=MY&algorithm=SHA256&counter=9223372036854775807")
            .unwrap();
    let batch = migration_uri(&[&a, &b]).unwrap();
    let restored = preview(&batch).unwrap();
    assert_eq!(restored.len(), 2);
    for (account, original) in restored.iter().zip([&a, &b]) {
        assert_eq!(account.uri(), original.uri());
        assert_eq!(account.code(59), original.code(59));
    }
    assert!(migration_uri(&[&a; 101]).is_err());
    let custom = parse("otpauth://totp/User?digits=7&period=45&secret=mzxw6").unwrap();
    assert_eq!(parse(&custom.uri()).unwrap().uri(), custom.uri());
    assert!(migration_uri(&[&custom]).is_err());
}

#[test]
fn vault_exports_and_duplicate_summary() {
    let s = Server::start();
    s.post("vault/init", json!({"password":"pw"}));
    let session = s.post("vault/unlock", json!({"password":"pw"}));
    let auth = format!(
        "{}X-Vault-Session: {}\r\n",
        s.auth,
        session["session"].as_str().unwrap()
    );
    let post = |route: &str, data: Value, status| -> Value {
        serde_json::from_str(&s.request(
            &format!("POST /api/vault/{route}"),
            &auth,
            &data.to_string(),
            status,
        ))
        .unwrap()
    };
    let a = parse("otpauth://hotp/test?counter=0&secret=MY").unwrap();
    let b = parse("otpauth://totp/demo?secret=MZXW6").unwrap();
    let batch = json!({"uri":migration_uri(&[&a,&b,&a]).unwrap()});
    assert!(!post("import/preview", batch.clone(), 200)
        .to_string()
        .contains("secret"));
    assert_eq!(
        post("import/commit", batch.clone(), 200),
        json!({"added":2,"skipped":1})
    );
    let codes = || {
        serde_json::from_str::<Value>(&s.request("GET /api/vault/codes", &auth, "", 200)).unwrap()
    };
    let accounts = codes()["accounts"].clone();
    let id = &accounts[0]["id"];
    assert_eq!(post("export/uri", json!({"id":id}), 200)["uri"], a.uri());
    post("hotp/next", json!({"id":id}), 200);
    assert_eq!(post("import/commit", batch, 200)["added"], 0);
    assert_eq!(codes()["accounts"][0]["counter"], "1");
    let q = json!({"ids":[id,accounts[1]["id"]]});
    s.call("vault/export/migration", q.clone(), 401);
    let exported = post("export/migration", q, 200);
    let restored = preview(exported["uri"].as_str().unwrap()).unwrap();
    assert_eq!(restored[0].counter, 1);
    assert_eq!(restored[1].uri(), b.uri());
}
#[test]
fn resumable_unicode_download() {
    let s = Server::start();
    s.request(
        "POST /api/share/stage",
        &format!("{}X-File-Name: %E4%B8%AD%20a.txt\r\n", s.auth),
        "abc",
        200,
    );
    s.post("share/start", json!({}));
    let state: Value =
        serde_json::from_str(&s.request("GET /api/share/status", &s.auth, "", 200)).unwrap();
    let url = state["URLs"][0].as_str().unwrap();
    let host = url.strip_prefix("http://").unwrap();
    let exchange = |request: &str, headers: &str, body: &str| {
        let mut stream = TcpStream::connect(host).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(stream,"{request} HTTP/1.1\r\nHost: {host}\r\nOrigin: {url}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    };
    let paired = exchange("POST /pair", "", &json!({"pin":state["PIN"]}).to_string());
    let pair: Value = serde_json::from_str(paired.split_once("\r\n\r\n").unwrap().1).unwrap();
    let file = state["Files"][0]["ID"].as_str().unwrap();
    let token = pair["token"].as_str().unwrap();
    let download = |method: &str, h: &str| {
        exchange(
            &format!("{method} /files/{file}"),
            &format!("X-Share-Token: {token}\r\n{h}"),
            "",
        )
    };
    let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let head = download("HEAD", "");
    assert!(head.contains(&format!("etag: \"{digest}\"")));
    assert!(head.contains(&format!("x-content-sha256: {digest}")));
    assert!(head.contains("filename*=UTF-8''%E4%B8%AD%20a%2Etxt"));
    let partial = download(
        "GET",
        &format!("Range: bytes=-2\r\nIf-Range: \"{digest}\"\r\n"),
    );
    assert!(partial.starts_with("HTTP/1.1 206") && partial.ends_with("\r\n\r\nbc"));
    assert!(download("GET", "Range: bytes=1-\r\nIf-Range: \"old\"\r\n").ends_with("\r\n\r\nabc"));
    assert!(
        download("GET", &format!("If-None-Match: W/\"{digest}\"\r\n")).starts_with("HTTP/1.1 304")
    );
    for range in ["bytes=3-", "bytes=-0", "bytes=+1-", "bytes=1-2,4-5"] {
        assert!(
            download("GET", &format!("Range: {range}\r\n")).contains("content-range: bytes */3")
        );
    }
}
