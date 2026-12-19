const LINKS: &str = r#"<link rel="icon" href="/favicon.ico" sizes="16x16 32x32">
<link rel="icon" type="image/png" sizes="16x16" href="/favicon-16x16.png">
<link rel="icon" type="image/png" sizes="32x32" href="/favicon-32x32.png">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">"#;
const MANIFEST: &str = r#"{"name":"Site","short_name":"Site","icons":[{"src":"icon-192.png","sizes":"192x192","type":"image/png"},{"src":"icon-512.png","sizes":"512x512","type":"image/png"}],"display":"standalone","start_url":"/"}"#;
use super::*;
use serde_json::{json, Value};

pub fn palette(m: &Img) -> Result<Value> {
    if !valid(m.width(), m.height()) {
        return Err("invalid image dimensions".into());
    }
    let mut bins = vec![[0u64; 4]; 4096];
    let mut total = 0;
    for p in m.pixels() {
        let [r, g, b, a] = p.0.map(u64::from);
        let v = &mut bins[((r >> 4) * 256 + (g >> 4) * 16 + (b >> 4)) as usize];
        total += a;
        v[0] += a;
        v[1] += a * r;
        v[2] += a * g;
        v[3] += a * b
    }
    if total == 0 {
        return Err("image is transparent".into());
    }
    bins.sort_by_key(|v| std::cmp::Reverse(v[0]));
    let mut css = String::from(":root {\n");
    let mut colors = vec![];
    for (i, [n, r, g, b]) in bins.into_iter().take(8).enumerate() {
        if n == 0 {
            break;
        }
        let [r, g, b] = [r, g, b].map(|v| (v + n / 2) / n);
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let rgb = format!("rgb({r}, {g}, {b})");
        let [r, g, b] = [r, g, b].map(|v| v as f64 / 255.);
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let d = hi - lo;
        let l = (hi + lo) / 2.;
        let (h, s) = if d == 0. {
            (0., 0.)
        } else {
            (
                if hi == r {
                    (g - b) / d
                } else if hi == g {
                    2. + (b - r) / d
                } else {
                    4. + (r - g) / d
                },
                d / (1. - (2. * l - 1.).abs()),
            )
        };
        let hsl = format!(
            "hsl({}, {:.0}%, {:.0}%)",
            (h * 60. + 360.).round() as i32 % 360,
            s * 100.,
            l * 100.
        );
        css += &format!("  --color-{}: {hex};\n", i + 1);
        let percent = (n as f64 * 10000. / total as f64).round() / 100.;
        colors.push(json!({"hex":hex,"rgb":rgb,"hsl":hsl,"percent":if percent.fract()==0.{json!(percent as u32)}else{json!(percent)}}))
    }
    Ok(json!({"colors":colors,"css":css+"}"}))
}
pub fn favicon(m: &Img) -> Result<Vec<u8>> {
    if !valid(m.width(), m.height()) {
        return Err("invalid image dimensions".into());
    }
    // This fixed eight-entry ZIP uses data descriptors and zero timestamps
    // as in archive/zip. The bounded icon dimensions rule out ZIP64.
    let mut archive = vec![];
    let mut directory = vec![];
    let mut add = |name: &str, b: &[u8]| {
        let data = deflate::compress(b, true);
        let mut crc = flate2::Crc::new();
        crc.update(b);
        let sizes = [crc.sum(), data.len() as u32, b.len() as u32].map(u32::to_le_bytes);
        let offset = (archive.len() as u32).to_le_bytes();
        let flags = [20, 0, 8, 0, 8, 0, 0, 0, 0, 0];
        let lengths = [name.len() as u8, 0, 0, 0];
        archive.extend(b"PK\x03\x04");
        archive.extend(flags);
        archive.extend([0; 12]);
        archive.extend(lengths);
        archive.extend(name.as_bytes());
        archive.extend(data);
        archive.extend(b"PK\x07\x08");
        archive.extend(sizes.as_flattened());
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(flags);
        directory.extend(sizes.as_flattened());
        directory.extend(lengths);
        directory.extend([0; 10]);
        directory.extend(offset);
        directory.extend(name.as_bytes());
    };
    let mut ico = vec![0, 0, 1, 0, 2, 0];
    let mut payload = vec![];
    let (w, h) = m.dimensions();
    for (size, name) in [
        (16, "favicon-16x16.png"),
        (32, "favicon-32x32.png"),
        (180, "apple-touch-icon.png"),
        (192, "icon-192.png"),
        (512, "icon-512.png"),
    ] {
        let scale = w.max(h) as f64 / size as f64;
        let pos = |i: u32, d: u32| (i as f64 - size as f64 / 2. + 0.5) * scale + d as f64 / 2.;
        let dst = Img::from_fn(size, size, |x, y| {
            let (x, y) = (pos(x, w), pos(y, h));
            if (0.0..w as f64).contains(&x) && (0.0..h as f64).contains(&y) {
                sample(m, x - 0.5, y - 0.5)
            } else {
                Rgba([0; 4])
            }
        });
        let data = encode(&dst, "png", 100)?;
        add(name, &data);
        if size <= 32 {
            ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            ico.extend((data.len() as u32).to_le_bytes());
            ico.extend((38 + payload.len() as u32).to_le_bytes());
            payload.extend(data)
        }
    }
    ico.extend(payload);
    add("favicon.ico", &ico);
    add("site.webmanifest", MANIFEST.as_bytes());
    add("links.html", LINKS.as_bytes());
    let start = archive.len() as u32;
    let size = directory.len() as u32;
    archive.extend(directory);
    archive.extend(b"PK\x05\x06\0\0\0\0\x08\0\x08\0");
    archive.extend(size.to_le_bytes());
    archive.extend(start.to_le_bytes());
    archive.extend([0, 0]);
    Ok(archive)
}
