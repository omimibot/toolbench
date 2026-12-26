mod common;
use common::Server;
use data_encoding::BASE64;
use serde_json::json;
use std::{fs, io::Write};

#[test]
fn layered_decoding_and_bombs() {
    let s = Server::start();
    let source = "picoCTF{layers}";
    for steps in [
        vec!["to_hex", "b64e", "urle"],
        vec!["b32e", "b64url_e"],
        vec!["b58e"],
        vec!["b85e"],
        vec!["gzip_e"],
        vec!["zlib_e"],
        vec!["rot13"],
    ] {
        let encoded = s.post("ctf/chain", json!({"input":source,"steps":steps}));
        let decoded = s.post("ctf/decode", json!({"input":encoded["output"]}));
        assert_eq!(decoded["output"], source, "{steps:?} {decoded}");
        assert!(!decoded["trace"].as_array().unwrap().is_empty());
    }
    let rot = s.post("ctf/decode", json!({"input":"Uryyb jbeyq"}));
    assert_eq!(rot["output"], "Hello world");
    assert_eq!(rot["stop_reason"], "cycle");
    let bomb = s.post(
        "ctf/classic",
        json!({"algorithm":"gzip","input":"x".repeat(250000)}),
    );
    s.call("ctf/decode", json!({"input":bomb["output"]}), 400);
    s.call(
        "ctf/chain",
        json!({"input":bomb["output"],"steps":["gzip_d"]}),
        400,
    );
}
#[test]
fn binary_sections_and_flags() {
    let s = Server::start();
    let mut b = b"RIFF\0\0\0\0WEBP".to_vec();
    b.extend("picoCTF{wide}".encode_utf16().flat_map(u16::to_le_bytes));
    b.resize(2048, 0);
    b.extend((0..=255).cycle().take(2048));
    let v = s.post("ctf/inspect", json!({"data":BASE64.encode(&b)}));
    assert_eq!(v["magic"], "WebP");
    assert_eq!(v["flags"][0], "picoCTF{wide}");
    assert_eq!(v["utf16le"][0], "picoCTF{wide}");
    assert!(v["entropy_overall"].as_f64().unwrap() < 6.);
    assert_eq!(v["high_entropy"][0]["offset"], 2048);
    assert_eq!(v["high_entropy"][0]["peak"], 8.);
}
#[test]
fn supplied_key_round_trip() {
    let s = Server::start();
    for key in ["xor:0x42", "xor:key"] {
        let data = s.post("ctf/chain", json!({"input":"café 🐱","steps":[key,key]}));
        assert_eq!(data["output"], "café 🐱");
        assert_eq!(data["trace"][0]["operation"], "xor");
    }
}
#[cfg(target_os = "linux")]
#[test]
fn tree_skips_links_and_unreadable_entries() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let denied = p.join("denied");
    fs::create_dir(&denied).unwrap();
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).unwrap();
    symlink(p, p.join("loop")).unwrap();
    for name in ["a", "b"] {
        fs::write(p.join(name), "needle").unwrap()
    }
    let s = Server::start();
    for (route, field, want) in [
        ("disk/analyze", "bytes", 12),
        ("disk/duplicates", "potential_bytes", 6),
        ("system/search", "files_scanned", 2),
        ("system/manifest", "files", 2),
    ] {
        let mut q = json!({"path":p});
        if route == "system/search" {
            q["query"] = json!("needle")
        }
        if route == "system/manifest" {
            q["mode"] = json!("generate")
        }
        let v = s.post(route, q);
        assert_eq!(v[field], want);
        assert_eq!(v["truncated"], true);
        assert_eq!(
            v["skipped"],
            1 + usize::from(fs::read_dir(&denied).is_err())
        );
    }
    fs::set_permissions(denied, fs::Permissions::from_mode(0o700)).unwrap();
}
#[test]
fn portable_preview() {
    let s = Server::start();
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    fs::write(p.join("a"), "a").unwrap();
    fs::write(p.join("B"), "b").unwrap();
    for dest in [
        "b", "con.txt", "AUX", "prn", "NUL", "COM9", "lpt1.log", "bad.", "bad ", "a/b", "a\\b",
    ] {
        let v = s.post(
            "disk/rename/preview",
            json!({"path":p,"find":"a","replace":dest}),
        );
        assert_eq!(v["ready"], false, "{dest}");
        assert_eq!(v["preview"], "");
        assert!(v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["conflict"].is_string()));
    }
}
#[test]
fn subnet_boundaries() {
    let s = Server::start();
    for (addr, other, usable, contains, overlap) in [
        ("0.0.0.0/0", "192.0.2.0/24", "4294967294", true, true),
        ("10.1.0.1/31", "10.1.0.0/24", "2", false, true),
        ("10.1.0.1/32", "10.1.0.2", "1", false, false),
        (
            "::/0",
            "::1/128",
            "340282366920938463463374607431768211456",
            true,
            true,
        ),
        ("2001:db8::1/127", "2001:db8::", "2", true, true),
        ("::1/128", "127.0.0.1", "1", false, false),
    ] {
        let v = s.post("dev/cidr", json!({"input":addr,"other":other}));
        assert_eq!(v["usable"], usable);
        assert_eq!(v["contains"], contains);
        assert_eq!(v["overlap"], overlap);
    }
}
#[test]
fn archive_and_pattern_limits() {
    let s = Server::start();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    zip.start_file(
        "large",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(&vec![0; 500000]).unwrap();
    let b = zip.finish().unwrap().into_inner();
    s.call("security/archive", json!({"data":BASE64.encode(&b)}), 400);
    for (input, risk) in [("((a+))+$", true), ("(a|aa){2,}", true), ("([+*])+", false)] {
        assert_eq!(
            s.post("security/regex", json!({"input":input}))["risk"],
            risk
        )
    }
}
