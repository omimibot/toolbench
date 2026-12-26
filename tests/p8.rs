mod common;

use common::Server;
use data_encoding::{BASE64URL_NOPAD as URL, HEXLOWER};
use serde_json::json;

#[test]
fn jwt_warnings_and_strict_segments() {
    let s = Server::start();
    let head = URL.encode(br#"{"alg":"none"}"#);
    let claims = URL.encode(br#"{"exp":1,"nbf":4102444800,"iat":4102444800}"#);
    let token = format!("{head}.{claims}.");
    let v = s.post("dev/jwt", json!({"input":token,"secret":"key"}));
    assert_eq!(v["verified"], false);
    assert_eq!(v["expiry"], "expired");
    assert_eq!(v["time_status"]["nbf"], "not yet valid");
    assert_eq!(v["time_status"]["iat"], "future");
    let warnings = v["warnings"].to_string();
    for part in [
        "alg: none",
        "Missing JWT signature",
        "expired",
        "clock skew",
    ] {
        assert!(warnings.contains(part));
    }
    for (input, problem) in [
        (format!("{head}._w."), "UTF-8"),
        (format!("{head}.e31."), "base64url"),
        (format!("*.{claims}."), "header"),
        (format!("{token}!"), "signature"),
        (format!("{head}.W10."), "JSON object"),
    ] {
        let err = s.call("dev/jwt", json!({"input":input}), 400);
        assert!(err["error"].to_string().contains(problem), "{err}");
    }
}

#[test]
fn jwt_hmac_rejects_changes_at_both_ends() {
    let s = Server::start();
    for algorithm in ["HS256", "HS384", "HS512"] {
        let signed = s.post(
            "dev/jwt",
            json!({"mode":"sign","algorithm":algorithm,"secret":"key","payload":{"exp":4102444800_i64}}));
        let token = signed["token"].as_str().unwrap();
        let (body, tag) = token.rsplit_once('.').unwrap();
        let verify = |input: &str| s.post("dev/jwt", json!({"secret":"key","input":input}));
        let valid = verify(token);
        assert_eq!(valid["verified"], true);
        assert_eq!(valid["expiry"], "current");
        let bytes = URL.decode(tag.as_bytes()).unwrap();
        for i in [0, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert_eq!(
                verify(&format!("{body}.{}", URL.encode(&bad)))["verified"],
                false
            );
        }
        assert_eq!(verify(&format!("{body}."))["verified"], false);
    }
}

#[test]
fn certificates_and_san_bounds() {
    let s = Server::start();
    for sans in [
        "-a.example",
        "a..b",
        "x.*.org",
        "999.0.0.1",
        "::zz",
        "example.org,",
        &"a,".repeat(257),
    ] {
        s.call(
            "security/certgen",
            json!({"common_name":"dev","sans":sans}),
            400,
        );
    }
    for days in [json!(0), json!(-1), json!(826), json!(1.2)] {
        s.call(
            "security/certgen",
            json!({"common_name":"dev","validity_days":days}),
            400,
        );
    }
    for (days, key, alg) in [(1, "ed25519", "Ed25519"), (825, "ecdsa-p256", "ECDSA")] {
        let cert = s.post(
            "security/certgen",
            json!({"common_name":"dev","key_type":key,"validity_days":days,"sans":"*.example.org,127.0.0.1,::1"}));
        let parsed = s.post("security/x509", json!({"input":cert["output"]}));
        let block = &parsed["blocks"][0];
        assert_eq!(block["key_algorithm"], alg);
        assert_eq!(block["key_bits"], 256);
        assert_eq!(block["dns"][0], "*.example.org");
        assert_eq!(block["ip"], json!(["127.0.0.1", "::1"]));
        let mut pem = pem::parse(cert["output"].as_str().unwrap()).unwrap();
        let mut der = pem.contents().to_vec();
        der.push(0);
        pem = pem::Pem::new("CERTIFICATE", der);
        s.call("security/x509", json!({"input":pem::encode(&pem)}), 400);
    }
}

#[test]
fn key_metadata_and_redaction() {
    let s = Server::start();
    for (key, alg, bits) in [
        ("p256", "ECDSA", 256),
        ("ed25519", "Ed25519", 256),
        ("rsa", "RSA", 2048),
    ] {
        let pair = s.post("security/keygen", json!({"algorithm":key}));
        assert_eq!(pair["algorithm"], alg);
        assert_eq!(pair["bits"], bits);
        for kind in ["private_pem", "public_pem"] {
            let inspected = s.post("security/key-inspect", json!({"input":pair[kind]}));
            assert_eq!(inspected["algorithm"], alg);
            assert_eq!(inspected["bits"], bits);
            assert_eq!(inspected["public_pem"], pair["public_pem"]);
        }
    }
    for path in ["security/key-inspect", "security/x509"] {
        for value in [
            "SECRET!!",
            "U0VDUkVU",
            "SECRET\n-----BEGIN PRIVATE KEY-----",
        ] {
            let input = format!("-----BEGIN PRIVATE KEY-----\n{value}\n-----END PRIVATE KEY-----");
            let error = s.call(path, json!({"input":input}), 400).to_string();
            assert!(!error.contains("SECRET") && !error.contains("U0VDUkVU"));
        }
    }
}

#[test]
fn bounded_wire_previews_and_truncation() {
    let s = Server::start();
    let path = "analyze/protobuf";
    let mut data = vec![8, 1];
    for _ in 0..2048 {
        let mut n = data.len();
        let mut prefix = vec![10];
        while n >= 128 {
            prefix.push((n as u8) | 128);
            n >>= 7;
        }
        prefix.push(n as u8);
        prefix.append(&mut data);
        data = prefix;
    }
    let preview = s
        .post(path, json!({"input":HEXLOWER.encode(&data)}))
        .to_string();
    assert_eq!(preview.matches("nested").count(), 15);
    assert!(preview.contains("depth_limit"));
    for (tag, n) in [("09", 8), ("0d", 4), ("1208", 8), ("08", 10)] {
        for len in 0..n {
            let v = s.call(
                path,
                json!({"input":format!("{tag}{}","80".repeat(len))}),
                400,
            );
            assert!(v["error"].to_string().contains("truncated"));
        }
    }
    for input in [
        "08ffffffffffffffffff02".into(),
        "0800".repeat(1001),
        "0a020801".repeat(501),
    ] {
        s.call(path, json!({"input":input}), 400);
    }
    let v = s.post(
        path,
        json!({"input":"08010d0000803f11000000000000f03f1a03e4b8ad22020001"}),
    );
    let fields = &v["fields"];
    assert_eq!(fields[0]["sint64"], "-1");
    assert_eq!(fields[1]["float32"], 1.0);
    assert_eq!(fields[2]["float64"], 1.0);
    assert_eq!(fields[3]["utf8"], "中");
    assert!(fields[4].get("utf8").is_none());
}

#[test]
fn shell_literals_and_curl_flags() {
    let s = Server::start();
    let body = "a'b’$HOME`id`\r\n; echo test";
    let escaped = s.post(
        "dev/ascii",
        json!({"input":body,"mode":"escape","format":"shell"}),
    );
    let literal = escaped["output"].as_str().unwrap();
    assert_eq!(literal, "'a'\\''b’$HOME`id`\r\n; echo test'");
    let cmd=format!("curl --compressed \\\r\n-XPUT -H'X-Test: value' -uu:p -dx --data-raw {literal} https://example.org");
    let v = s.post("dev/curl", json!({"input":cmd}));
    for key in ["go", "python", "javascript", "powershell"] {
        let code = v[key].as_str().unwrap();
        for part in ["Basic dTpw", "X-Test", "PUT", "$HOME`id`"] {
            assert!(code.contains(part));
        }
    }
    assert!(v["powershell"]
        .as_str()
        .unwrap()
        .contains("('x&a''b’’$HOME`id`' + [char]13 + '' + [char]10 + '; echo test')"));
    for arg in [
        "-d 'a\0b'",
        "-H 'X: ok\r\nY: bad'",
        "-A 'x\ny'",
        "-H 'bad name: value'",
        "-d @file",
        "-X",
    ] {
        s.call(
            "dev/curl",
            json!({"input":format!("curl https://example.org {arg}")}),
            400,
        );
    }
    s.call(
        "dev/ascii",
        json!({"mode":"escape","format":"shell","input":"a\0b"}),
        400,
    );
}
