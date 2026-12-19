//! Byte fingerprints from the original conversion and PDF packages with Go 1.27.5.
//! Reconstruct the inputs to avoid checking generated binary files into Git.
use image::{Rgba, RgbaImage};
use ring::digest::{digest, SHA256};
use toolbench::{
    bitmap,
    convert::{self, data, Options},
    pdf,
};
fn check(data: &[u8], expected: &str) {
    assert_eq!(
        data_encoding::HEXLOWER.encode(digest(&SHA256, data).as_ref()),
        expected
    )
}
fn source(w: u32, h: u32) -> RgbaImage {
    let mut m = RgbaImage::new(w, h);
    for (i, b) in m.as_mut().iter_mut().enumerate() {
        *b = (i * 19 + i / 7 + if w == 96 { 0 } else { i * i / 5687 }) as u8
    }
    m
}
#[test]
fn go_exports() {
    let src = convert::encode(&source(96, 64), "png", 90).unwrap();
    check(
        &src,
        "7974eec795a812e8e7c1cf1e7dde29be78a0c30ef6505829ab69f0ba3842f1b1",
    );
    let opt = Options {
        crop_x: 2,
        crop_y: 3,
        crop_w: 88,
        crop_h: 60,
        width: 73,
        height: 46,
        rotate: 90,
        watermark_text: "Test".into(),
        watermark_pos: "tiled".into(),
        grayscale: true,
        ..Default::default()
    };
    let m = convert::decode(&src, &opt).unwrap();
    for (f, hash) in [
        (
            "bmp",
            "2f85f4b35105314f219542862526d33f5981b00e9046b7e6fc9275dca6325b25",
        ),
        (
            "jpeg",
            "cb7e9e08a039f77303c1e7e023a2e64d53e008706ce1035dabb0eac30b7bbc0f",
        ),
        (
            "png",
            "9a1540e196c392b42262262c3f484215b0287f4a68600d32487b7108cdbabb6b",
        ),
        (
            "gif",
            "3d305bd34acadc2486e843d825fc62f4f17367adf2c478a3a5a0fadd557653e1",
        ),
    ] {
        let b = convert::encode(&m, f, 90).unwrap();
        check(&b, hash);
        assert_eq!(convert::inspect(&b).unwrap(), (46, 73));
        if f == "jpeg" {
            let pdf = pdf::stitch(std::slice::from_ref(&b), Default::default()).unwrap();
            assert!(pdf.windows(b.len()).any(|s| s == b))
        }
    }
    check(
        &convert::favicon(&m).unwrap(),
        "79aff0e6a4d35220315003678b7bbe56669f6027f2d6b350f44e86e1cfc837d4",
    );
    check(
        &pdf::stitch(std::slice::from_ref(&src), Default::default()).unwrap(),
        "8472ee23895698d3f8340f66ae90e083dec3d79be1c95b24e86f455a569bb437",
    );
    check(
        &pdf::text_pdf(pdf::Document {
            input: "# Wave Three\n- Item\n```\nsample\n```".into(),
            ..Default::default()
        })
        .unwrap(),
        "8c29a364da210a2dcf6a5bef9487949d1af5e35e1bb3b00ec61803d7cee52734",
    );
    check(
        &convert::animated(&[src.clone(), src], 250, 0, 640, 640).unwrap(),
        "3d8364000fe90e5114aee8f164f9cb1ac446a22b5017ebd3c914813e35709c0c",
    );
}
#[test]
fn gif_dictionary_reset() {
    let src = convert::encode(&source(287, 234), "png", 90).unwrap();
    check(
        &src,
        "e3b7a57ba47ced085895b62bf3614af9115446e119837723aa958aba11512d14",
    );
    check(
        &convert::animated(&[src.clone(), src], 250, 0, 640, 640).unwrap(),
        "187fa17417f8d7c283cc168ee1c1ebe5e2600512773b050280f82a1567640c96",
    );
}
#[test]
fn bounds_and_alpha() {
    assert!(bitmap::valid(" !~"));
    assert!(!bitmap::valid("a\n"));
    assert!(!bitmap::pixel("X", 5, 0));
    let m = RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
    let src = convert::encode(&m, "bmp", 100).unwrap();
    assert_eq!(convert::decode(&src, &Default::default()).unwrap(), m);
    let resized = convert::decode(
        &src,
        &Options {
            width: 1,
            height: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(resized[(0, 0)], Rgba([255, 0, 0, 128]));
    assert_eq!(convert::palette(&m).unwrap()["colors"][0]["hex"], "#FF0000");
    for opt in [
        Options {
            width: 8193,
            ..Default::default()
        },
        Options {
            crop_x: 1,
            crop_w: i64::MAX,
            crop_h: 1,
            ..Default::default()
        },
        Options {
            rotate: 45,
            ..Default::default()
        },
        Options {
            width: 5001,
            height: 5000,
            ..Default::default()
        },
    ] {
        assert!(convert::decode(&src, &opt).is_err())
    }
    assert!(convert::inspect(&vec![0; convert::MAX + 1]).is_err());
    let mut budget = convert::Budget::default();
    let opts = Options {
        width: 5000,
        height: 5000,
        ..Default::default()
    };
    assert!(budget.reserve(&src, &opts).is_ok());
    assert!(budget.reserve(&src, &opts).is_ok());
    assert!(budget.reserve(&src, &opts).is_err());
}
#[test]
fn documents() {
    let b = pdf::text_pdf(pdf::Document {
        input: "long paragraph ".repeat(3000),
        ..Default::default()
    })
    .unwrap();
    let s = std::str::from_utf8(&b).unwrap();
    let start = s
        .split("startxref\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    for (i, line) in s[start..]
        .lines()
        .skip(3)
        .take_while(|l| l.ends_with(" n "))
        .enumerate()
    {
        let offset = line[..10].parse::<usize>().unwrap();
        assert!(s[offset..].starts_with(&format!("{} 0 obj", i + 1)))
    }
    assert!(pdf::inspect(&b).unwrap()["pages"].as_u64().unwrap() > 1);
    let doc = br"%PDF-1.7
1 0 obj <</Type/Page>> endobj
3 0 obj <</Title(One \(two\))/Author<FEFF00410042>/Subject(\101)>> endobj
trailer <</Info 3 0 R>>";
    let v = pdf::inspect(doc).unwrap();
    assert_eq!(v["info"]["Author"], "AB");
    assert_eq!(v["info"]["Title"], "One (two)");
    assert_eq!(v["info"]["Subject"], "A");
    assert_eq!(
        pdf::inspect(&[doc.as_slice(), b"/Encrypt"].concat()).unwrap()["info"],
        serde_json::json!({})
    );
}
#[test]
fn structured() {
    for (from, to, input, expected) in [
        (
            "json",
            "csv",
            r#"[{"z":"a,b","a":42}]"#,
            "a,z\n42,\"a,b\"\n",
        ),
        (
            "csv",
            "markdown",
            "b,a\nx|y,z",
            "| a | b |\n| --- | --- |\n| z | x\\|y |\n",
        ),
        (
            "markdown",
            "csv",
            "| a | b |\n| :--- | ---: |\n| z | x\\|y |",
            "a,b\nz,x|y\n",
        ),
        (
            "yaml",
            "toml",
            "site:\n  host: localhost\n  ports:\n    - 80\n    - 443",
            "[site]\nhost = \"localhost\"\nports = [80,443]\n",
        ),
        ("toml", "yaml", "[a.b]\nx = true", "a:\n  b:\n    x: true\n"),
        (
            "yaml",
            "csv",
            "- name: one\n  i: 1\n- name: two\n  i: 2",
            "i,name\n1,one\n2,two\n",
        ),
        (
            "env",
            "env",
            "# Example\nB='x=y'\nA=123",
            "A=\"123\"\nB=\"x=y\"\n",
        ),
    ] {
        assert_eq!(data::convert(from, to, input).unwrap(), expected)
    }
    for (f, s) in [
        ("yaml", "a: &ref hello"),
        ("yaml", "a: 1\na: 2"),
        ("toml", "[[tables]]"),
        ("csv", "x,x\n1,2"),
        ("env", "bad key=v"),
    ] {
        assert!(data::convert(f, "json", s).is_err())
    }
}
