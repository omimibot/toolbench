mod common;

use flate2::{write::ZlibEncoder, Compression};
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};
use std::io::Write;
use toolbench::{
    convert::{self, data::convert},
    pdf,
};

#[test]
fn object_scanner_skips_payloads() {
    let fake = b"endstream\nendobj\n77 0 obj <</Type /Page /Encrypt true>> endobj\n";
    let mut z = ZlibEncoder::new(Vec::new(), Compression::none());
    z.write_all(fake).unwrap();
    let compressed = z.finish().unwrap();
    let mut b = br"%PDF-1.7
% /Encrypt /Type /Page
1 0 obj << /Type /Pages /Count 90 /Noise << /Type /Page >> >> endobj
2 0 obj << /Type% comment
/Page /Title (test (/Type /Page) /Encrypt) >> endobj
3 0 obj << /Title (One \(two\)) /Author <FEFF 738B D83D DE03> /Producer (A\040B) >> endobj
"
    .to_vec();
    for (i, bytes, filter) in [
        (4, fake.as_slice(), ""),
        (5, &compressed, "/Filter /FlateDecode"),
    ] {
        writeln!(b, "{i} 0 obj << /Length {} {filter} >> stream", bytes.len()).unwrap();
        b.extend(bytes);
        b.extend(b"\nendstream\nendobj\n");
    }
    b.extend(b"trailer <</Info 3 0 R>>");
    let v = pdf::inspect(&b).unwrap();
    assert_eq!(
        v,
        json!({"version":"1.7","pages":1,"bytes":b.len(),"encrypted":false,"info":{"Author":"王😃","Title":"One (two)","Producer":"A B"}})
    );
    b.extend(b"\ntrailer <</Encrypt 6 0 R>>");
    let v = pdf::inspect(&b).unwrap();
    assert_eq!(v["encrypted"], true);
    assert_eq!(v["info"], json!({}));
}

#[test]
fn corrupt_and_excessive_objects() {
    for tail in [
        "",
        "<< /Title (bad",
        "<< /Type /Page >>",
        "<</Length 999>> stream\nx",
        "<<>>stream\n/Type /Page",
        "[[[[",
        "<dead",
    ] {
        assert!(pdf::inspect(format!("%PDF-1.5\n1 0 obj {tail}").as_bytes()).is_err());
    }
    let b = format!("%PDF-1.5\n{}", "1 0 obj null endobj\n".repeat(100001));
    assert!(pdf::inspect(b.as_bytes()).unwrap_err().contains("budget"));
    assert!(pdf::inspect(&vec![0; pdf::MAX_INSPECT + 1]).is_err());
}

#[test]
fn oriented_jpeg_and_page_layout() {
    let pixels = RgbaImage::from_fn(32, 16, |x, _| {
        if x < 16 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    let mut jpeg = convert::encode(&pixels, "jpeg", 95).unwrap();
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    jpeg.splice(2..2, exif.iter().copied());
    let image = convert::decode(&jpeg, &Default::default()).unwrap();
    assert_eq!(image.dimensions(), (16, 32));
    assert!(image[(8, 4)][0] > 200 && image[(8, 28)][2] > 200);
    for (preset, size) in [
        ("fit", "36.000000 52.000000"),
        ("auto", "36.000000 52.000000"),
        ("letter", "612.000000 792.000000"),
        ("a4", "595.280000 841.890000"),
    ] {
        let b = pdf::stitch(
            std::slice::from_ref(&jpeg),
            pdf::Options {
                page_size: preset.into(),
                margin_pt: 10,
                ..Default::default()
            },
        )
        .unwrap();
        let text = String::from_utf8_lossy(&b);
        assert!(text.contains(&format!("/MediaBox [0 0 {size}]")));
        assert!(text.contains("/Width 16 /Height 32"));
        assert!(!text.contains("Exif"));
        assert_eq!(pdf::inspect(&b).unwrap()["pages"], 1);
    }
    jpeg.truncate(jpeg.len() - 2);
    assert!(pdf::stitch(&[jpeg], Default::default())
        .unwrap_err()
        .contains("image 1"));
}

#[test]
fn oversized_and_invalid_images() {
    let mut png = convert::encode(&RgbaImage::new(1, 1), "png", 90).unwrap();
    for side in [0u32, 5001, u32::MAX] {
        png[16..20].copy_from_slice(&side.to_be_bytes());
        png[20..24].copy_from_slice(&side.to_be_bytes());
        let crc = crc32fast::hash(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(convert::decode(&png, &Default::default()).is_err());
    }
    let gif = b"GIF89a\x01\0\x01\0\0\0\0,\0\0\0\0\xff\xff\xff\xff\0\x02\x02D\x01\0;";
    assert!(convert::inspect(gif).is_err());
    assert!(convert::favicon(&RgbaImage::new(0, 2)).is_err());
    assert!(convert::animated(&[png.clone(), png], 20, 0, 100, 100).is_err());
}

#[test]
fn csv_routes_share_values_and_errors() {
    let server = common::Server::start();
    let input = "\u{feff}a,b\r\n雪,\"a\r\nb\"\"c\"\r\n";
    let v: Value = serde_json::from_str(&convert("csv", "json", input).unwrap()).unwrap();
    let view = server.post("dev/csv-explore", json!({"input":input,"export":"json"}));
    assert_eq!(v, json!([{"a":"雪","b":"a\nb\"c"}]));
    assert_eq!(
        v,
        serde_json::from_str::<Value>(view["export"].as_str().unwrap()).unwrap()
    );
    for (s, loc) in [
        ("a,b\n雪\"x,2", "2, column 2"),
        ("a,b\n1,\"雪\"x", "2, column 6"),
        ("a,b\n1,\"雪\n😃", "3, column 2"),
        ("a,b\n雪", "2, column 2"),
        ("a,b\n1,2,3", "2, column 4"),
    ] {
        let e = convert("csv", "json", s).unwrap_err();
        assert!(e.contains(loc), "{e}");
        assert_eq!(
            server.call("dev/csv-explore", json!({"input":s}), 400)["error"],
            e
        );
    }
}

#[test]
fn structured_round_trips() {
    for format in ["yaml", "toml"] {
        let json = r#"{"name":"雪","x":{"a":[1,2],"ok":true}}"#;
        let encoded = convert("json", format, json).unwrap();
        let decoded = convert(format, "json", &encoded).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&decoded).unwrap(),
            serde_json::from_str::<Value>(json).unwrap()
        );
    }
    assert_eq!(convert("csv", "csv", "a\n\"\"\n").unwrap(), "a\n\"\"\n");
    assert!(convert("json", "yaml", &" ".repeat((1 << 20) + 1)).is_err());
}

#[test]
fn unicode_parse_errors() {
    let s = common::Server::start();
    let e = s.call(
        "dev/json-schema",
        json!({"mode":"infer","input":"[雪]"}),
        400,
    );
    assert!(e["error"].as_str().unwrap().contains('雪'), "{e}");
    let xml = s.post("convert/xml", json!({"input":"<雪></雨>"}));
    assert_eq!(xml["valid"], false);
    assert_eq!(xml["column"], 8);
    for (path, input) in [
        ("system/mac", "éééééé"),
        ("security/x509", "-----BEGIN 🦀-----"),
        ("analyze/protobuf", "08é"),
    ] {
        assert!(s.call(path, json!({"input":input}), 400)["error"].is_string());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn controlled_pin_rejects_links() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::Builder::new()
        .prefix("toolbench-pin-")
        .tempdir()
        .unwrap();
    let file = dir.path().join("image.png");
    let target = dir.path().join("other");
    std::fs::write(&target, b"test").unwrap();
    symlink(&target, &file).unwrap();
    assert!(toolbench::pin::window(&file, 100, "test")
        .unwrap_err()
        .to_string()
        .contains("controlled"));
    std::fs::remove_file(&file).unwrap();
    std::fs::hard_link(&target, &file).unwrap();
    assert!(toolbench::pin::window(&file, 100, "test").is_err());
}
