//! Byte mode, fixed level M. qrcodegen supplies the GF(256) RS blocks,
//! interleaving, BCH and placement. Score the completed symbols as Go does.
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    ExtendedColorType, ImageEncoder,
};
use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};
use std::fmt::Write;
const CAP: [usize; 10] = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213];
const FULL: &str = "QR payload exceeds version 10-M capacity (213 bytes)";
pub struct Code {
    pub version: usize,
    modules: Vec<bool>,
}
fn matrix(segment: &QrSegment, v: usize, m: u8) -> Vec<bool> {
    let version = Version::new(v as u8);
    let q = QrCode::encode_segments_advanced(
        std::slice::from_ref(segment),
        QrCodeEcc::Medium,
        version,
        version,
        Some(Mask::new(m)),
        false,
    )
    .expect("version chosen from byte-mode capacity table");
    let n = q.size();
    (0..n * n).map(|i| q.get_module(i % n, i / n)).collect()
}
fn penalty(a: &[bool], n: usize) -> usize {
    let mut score = 0;
    let mut dark = 0;
    for (i, &b) in a.iter().enumerate() {
        dark += b as usize;
        if i >= n && i % n > 0 && a[i - 1] == b && a[i - n] == b && a[i - n - 1] == b {
            score += 3;
        }
    }
    for i in 0..n {
        for (start, step) in [(i * n, 1), (i, n)] {
            let (mut prev, mut run, mut bits) = (false, 0, 0);
            for j in 0..n {
                let b = a[start + j * step];
                run = if b == prev { run + 1 } else { 1 };
                prev = b;
                score += match run {
                    5 => 3,
                    6.. => 1,
                    _ => 0,
                };
                bits = (bits << 1 & 2047) | b as usize;
                if j >= 10 && matches!(bits, 0x5d0 | 0x05d) {
                    score += 40;
                }
            }
        }
    }
    score + 10 * ((20 * dark).abs_diff(10 * a.len()) / a.len())
}
pub fn encode(p: &[u8]) -> Result<Code, &'static str> {
    let version = 1 + CAP.iter().position(|&c| p.len() <= c).ok_or(FULL)?;
    let seg = QrSegment::make_bytes(p);
    let modules = (0..8)
        .map(|m| matrix(&seg, version, m))
        .min_by_key(|a| penalty(a, 17 + 4 * version))
        .expect("eight QR masks");
    Ok(Code { version, modules })
}
impl Code {
    pub fn svg(&self) -> String {
        let n = self.modules.len().isqrt();
        let s = n + 8;
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {s} {s}" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="white"/><path d=""#
        );
        for (i, &b) in self.modules.iter().enumerate() {
            if b {
                write!(out, "M{} {}h1v1h-1z", i % n + 4, i / n + 4)
                    .expect("writing to memory cannot fail");
            }
        }
        out + r#""/></svg>"#
    }
    pub fn png(&self, scale: usize) -> Result<Vec<u8>, &'static str> {
        if !(1..=64).contains(&scale) {
            return Err("invalid QR scale");
        }
        let n = self.modules.len().isqrt();
        let size = (n + 8) * scale;
        let mut pixels = vec![255; size * size];
        for (i, &b) in self.modules.iter().enumerate() {
            if b {
                let start = ((i / n + 4) * size + i % n + 4) * scale;
                for y in 0..scale {
                    let k = start + y * size;
                    pixels[k..k + scale].fill(0);
                }
            }
        }
        let mut out = vec![];
        PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive)
            .write_image(&pixels, size as u32, size as u32, ExtendedColorType::L8)
            .map_err(|_| "invalid QR symbol")?;
        Ok(out)
    }
}
pub fn image(s: &str) -> Result<String, &'static str> {
    Ok(format!(
        "data:image/png;base64,{}",
        data_encoding::BASE64.encode(&encode(s.as_bytes())?.png(6)?)
    ))
}
#[test]
fn go_matrices() {
    use ring::digest::*;
    let hashes = [
        "92f34ea2022f62654f500fbf847b139fe292c4b293c53849c09d28bf96b2d8a7",
        "95344ff4fa019263c1b3ea76c81a5bdbaa41e705d641b15665cc972d8b6c324a",
        "fa07c5f10827297642acd9684e71cbb86d00ed4b045b2414c036c0ebba6104c1",
        "41996792de039ddda6215e435e28a69748e7326d4cc3a84d50792ce3cfbbcb37",
        "cbc06785d8daea990cf3ac43307bb2458b644cb5661026caf3dee3372322e565",
        "f3a1f9a6f49e6f7b2c1221b49318101089a3255a76853a2e1e5bc8cc71b4923c",
        "7590d3832c53b72c7cff22f8c077aa0e0faa601e5605b2f6db8646d78ff7dc0b",
        "17d2736679f8140f44c63e573d95c420c028e9366cf80ab75b459dc44b832faa",
        "095f79ad64aa0a892644ced73eec6a04c02e14f61634303a48e15a4651f5cc5a",
        "f22ce6c5757c70d8d49f2ca785ae8bd52e8a029ea4d3755dfa9c3431290fbba3",
    ];
    // Hashes of Go Encode(...).SVG() include automatic mask selection.
    let svg_hashes = [
        "b3f270e5305af59074c12ced271e92b956de5c1d7fb27d734e7c7f2f304cccd6",
        "211a3f470be8c8c9f82370d5369ebf1367d5cbf64f78828ba537d0b92c0f19d5",
        "71922e511c5be87a4256c160d7b1ae520c4eb1eddd1afedf63b0cf1bc6759718",
        "a9ac4518b516471d9509905467966bd90d5d112ab7256d4c5ee76ae5edeedd53",
        "9f54825e6203c4a930450976404c580410e07947b1e5b1f7839a99b8cc3fd7fa",
        "98611aed190349dca7ffeb603208800de7facef27b05a5340cfa4c41c7d922d7",
        "b3190e1feff6bba577c025b5395a3cb3c99dab56c5e712c19d47cd84cab86c3b",
        "9c0422919f46a4d9116e1074eec03bbc4c7b0c20dec39272a3f3eeb9170e6d60",
        "80cbd5822cef699a3dfd84e7baea2569c8d333d70991083b4eb27eb6b6bcf9da",
        "41d87e8a234b03afb829f625c38ca4c769a35edab260cc6284c4f2ebf022b70c",
    ];
    for (i, size) in CAP.into_iter().enumerate() {
        let p = vec![b'a'; size];
        let c = encode(&p).expect("go matrices fixture");
        assert_eq!(c.version, i + 1);
        assert_eq!(
            data_encoding::HEXLOWER.encode(digest(&SHA256, c.svg().as_bytes()).as_ref()),
            svg_hashes[i]
        );
        let bytes = matrix(&QrSegment::make_bytes(&p), i + 1, 3)
            .into_iter()
            .map(u8::from)
            .collect::<Vec<_>>();
        assert_eq!(
            data_encoding::HEXLOWER.encode(digest(&SHA256, &bytes).as_ref()),
            hashes[i]
        );
        assert_eq!(
            encode(&vec![0; size + 1]).map(|c| c.version),
            if i == 9 { Err(FULL) } else { Ok(i + 2) }
        );
    }
    let c = encode(b"PRIVATE<&>").expect("go matrices fixture");
    assert!(!c.svg().contains("PRIVATE"));
    assert!(c.png(0).is_err());
    assert_eq!(
        &c.png(4).expect("go matrices fixture")[16..20],
        &116u32.to_be_bytes()
    );
}
