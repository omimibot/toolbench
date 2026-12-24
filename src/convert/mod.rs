use image::{metadata::Orientation, ImageDecoder, ImageReader, Rgba, RgbaImage as Img};
use std::io::Cursor;
mod animation;
mod bmp;
pub(crate) mod csv;
pub mod data;
pub(crate) mod deflate;
mod icons;
mod jpeg;
mod png;
pub use animation::*;
pub use icons::*;
pub type Result<T> = std::result::Result<T, String>;
pub const MAX: usize = 16 << 20;
const BOUNDS: &str = "image exceeds 16 MiB, 8192 per side or 25 million pixels";
fn valid(w: u32, h: u32) -> bool {
    (1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 25_000_000
}
fn reader(b: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>> {
    let mut r = ImageReader::new(Cursor::new(b))
        .with_guessed_format()
        .map_err(err)?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(8192);
    l.max_image_height = Some(8192);
    l.max_alloc = Some(256 << 20);
    r.limits(l);
    Ok(r)
}
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn inspect(b: &[u8]) -> Result<(u32, u32)> {
    header(b).map(|(size, _)| size)
}
fn header(b: &[u8]) -> Result<((u32, u32), Orientation)> {
    if b.len() > MAX {
        return Err(BOUNDS.into());
    }
    if b.starts_with(b"BM") {
        return Ok((bmp::inspect(b)?, Orientation::NoTransforms));
    }
    let r = reader(b)?;
    if r.format().is_none() {
        return Err("image: unknown format".into());
    }
    let format = r.format();
    let mut decoder = r
        .into_decoder()
        .map_err(|e| format!("invalid image header: {e}"))?;
    let (w, h) = decoder.dimensions();
    if !valid(w, h) {
        return Err(BOUNDS.into());
    }
    let orientation = match format {
        Some(image::ImageFormat::Jpeg) => {
            if !b.windows(2).any(|v| v == [255, 217]) {
                return Err("truncated JPEG: missing end marker".into());
            }
            decoder.orientation().map_err(err)?
        }
        Some(image::ImageFormat::Gif) => {
            // The frame descriptor has its own dimensions, independent of the canvas.
            let mut gif = gif::DecodeOptions::new().read_info(b).map_err(err)?;
            let frame = gif
                .next_frame_info()
                .map_err(err)?
                .ok_or("GIF has no image frame")?;
            if frame.width == 0
                || frame.height == 0
                || u32::from(frame.left) + u32::from(frame.width) > w
                || u32::from(frame.top) + u32::from(frame.height) > h
            {
                return Err("invalid GIF frame dimensions or offset".into());
            }
            Orientation::NoTransforms
        }
        _ => Orientation::NoTransforms,
    };
    let size = match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (h, w),
        _ => (w, h),
    };
    Ok((size, orientation))
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub width: i64,
    pub height: i64,
    pub rotate: i64,
    pub preserve_aspect: bool,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub grayscale: bool,
    pub crop_x: i64,
    pub crop_y: i64,
    pub crop_w: i64,
    pub crop_h: i64,
    pub watermark_text: String,
    pub watermark_pos: String,
    pub watermark_opacity: i64,
}
impl Options {
    fn size(&self, (a, b): (u32, u32)) -> Result<(u32, u32)> {
        let (mut a, mut b) = (a as i64, b as i64);
        let (x, y, c, d) = (self.crop_x, self.crop_y, self.crop_w, self.crop_h);
        if [x, y, c, d] != [0; 4] {
            if x < 0 || y < 0 || c <= 0 || d <= 0 || x > a - c || y > b - d {
                return Err("crop must be a positive rectangle inside the image".into());
            }
            (a, b) = (c, d)
        }
        let (mut w, mut h) = (self.width, self.height);
        if !(0..=8192).contains(&w)
            || !(0..=8192).contains(&h)
            || !matches!(self.rotate, 0 | 90 | 180 | 270)
        {
            return Err("invalid dimensions or rotation".into());
        }
        if w + h == 0 {
            (w, h) = (a, b)
        } else if w == 0 || h == 0 || self.preserve_aspect {
            if w == 0 || h != 0 && w * b > h * a {
                w = ((h * a + b / 2) / b).max(1)
            } else {
                h = ((w * b + a / 2) / a).max(1)
            }
        }
        if !valid(w as _, h as _) {
            return Err(BOUNDS.into());
        }
        Ok((w as _, h as _))
    }
}
#[derive(Default)]
pub struct Budget {
    encoded: usize,
    processing: usize,
}
impl Budget {
    pub fn reserve(&mut self, b: &[u8], o: &Options) -> Result<(u32, u32)> {
        if b.len() > (64 << 20) - self.encoded {
            return Err("combined images exceed 64 MiB".into());
        }
        let (x, y) = inspect(b)?;
        let (w, h) = o.size((x, y))?;
        let cost = b.len() + 8 * (x * y + w * h) as usize;
        if cost > (512 << 20) - self.processing {
            return Err("aggregate image budget exceeded".into());
        }
        self.processing += cost;
        self.encoded += b.len();
        Ok((w, h))
    }
}
fn sample(m: &Img, x: f64, y: f64) -> Rgba<u8> {
    let (x, y) = (x.max(0.), y.max(0.));
    let (dx, dy) = (x.fract(), y.fract());
    let mut sum = [0.; 4];
    for (k, t) in [
        (1. - dx) * (1. - dy),
        dx * (1. - dy),
        (1. - dx) * dy,
        dx * dy,
    ]
    .into_iter()
    .enumerate()
    {
        let p = m.get_pixel(
            (x as u32 + k as u32 % 2).min(m.width() - 1),
            (y as u32 + k as u32 / 2).min(m.height() - 1),
        );
        let v = p[3] as f64 * t;
        sum[3] += v;
        for j in 0..3 {
            sum[j] += v * p[j] as f64
        }
    }
    let a = sum[3];
    if a < 0.5 {
        return Rgba([0; 4]);
    }
    Rgba(std::array::from_fn(|j| {
        if j == 3 {
            a.round() as u8
        } else {
            (sum[j] / a).round() as u8
        }
    }))
}
pub fn decode(b: &[u8], o: &Options) -> Result<Img> {
    decode_oriented(b, o).map(|(m, _)| m)
}
pub(crate) fn decode_oriented(b: &[u8], o: &Options) -> Result<(Img, bool)> {
    let (size, orientation) = header(b)?;
    let (w, h) = o.size(size)?;
    let mut m = if b.starts_with(b"BM") {
        bmp::decode(b)?
    } else {
        let mut image = reader(b)?
            .decode()
            .map_err(|e| format!("invalid image data: {e}"))?;
        image.apply_orientation(orientation);
        image.into_rgba8()
    };
    if o.crop_w > 0 {
        m = image::imageops::crop_imm(
            &m,
            o.crop_x as _,
            o.crop_y as _,
            o.crop_w as _,
            o.crop_h as _,
        )
        .to_image()
    }
    let (a, c) = m.dimensions();
    if (w, h) != (a, c) || o.flip_horizontal || o.flip_vertical || o.grayscale || o.rotate != 0 {
        let mut out = if o.rotate % 180 == 0 {
            Img::new(w, h)
        } else {
            Img::new(h, w)
        };
        for y in 0..h {
            for x in 0..w {
                let mut p = if (w, h) == (a, c) {
                    *m.get_pixel(x, y)
                } else {
                    sample(
                        &m,
                        (x as f64 + 0.5) * a as f64 / w as f64 - 0.5,
                        (y as f64 + 0.5) * c as f64 / h as f64 - 0.5,
                    )
                };
                if o.grayscale {
                    let gray = ((19595 * p[0] as u64 + 38470 * p[1] as u64 + 7471 * p[2] as u64)
                        * 257
                        + 32768)
                        >> 24;
                    p.0[..3].fill(gray as u8)
                }
                let i = if o.flip_horizontal { w - 1 - x } else { x };
                let j = if o.flip_vertical { h - 1 - y } else { y };
                let (i, j) = match o.rotate {
                    90 => (h - 1 - j, i),
                    180 => (w - 1 - i, h - 1 - j),
                    270 => (j, w - 1 - i),
                    _ => (i, j),
                };
                out.put_pixel(i, j, p)
            }
        }
        m = out
    }
    watermark(&mut m, o)?;
    Ok((m, orientation != Orientation::NoTransforms))
}
fn watermark(m: &mut Img, o: &Options) -> Result<()> {
    let t = &o.watermark_text;
    if t.is_empty() {
        return Ok(());
    }
    let opacity = match o.watermark_opacity {
        0 => 60,
        n => n,
    };
    if t.len() > 128 || !crate::bitmap::valid(t) || !(10..=100).contains(&opacity) {
        return Err("use up to 128 printable ASCII characters and 10–100% opacity".into());
    }
    let (w, h) = m.dimensions();
    let cols = t.len() as u32 * 6 - 1;
    let s = (w / cols).min(h / 7).min((w.min(h) / 180).max(1));
    if s == 0 {
        return Err("watermark does not fit this image".into());
    }
    let (tw, th) = (cols * s, 7 * s);
    let pad = (3 * s).min((w - tw) / 2).min((h - th) / 2);
    let mut stamp = |x: u32, y: u32| {
        for (offset, shade) in [(s, 0u64), (0, 255)] {
            for j in 0..th {
                for i in 0..tw {
                    if crate::bitmap::pixel(t, (i / s) as _, (j / s) as _) {
                        if let Some(p) = m.get_pixel_mut_checked(x + i + offset, y + j + offset) {
                            let a = (opacity * 255 / 100) as u64 * 257;
                            let d = 257 * p[3] as u64;
                            let alpha = a + d * (65535 - a) / 65535;
                            for v in &mut p.0[..3] {
                                let premul = *v as u64 * d / 255;
                                *v = (((shade * a / 255 + premul * (65535 - a) / 65535) * 65535
                                    / alpha)
                                    >> 8) as u8
                            }
                            p[3] = (alpha >> 8) as u8;
                        }
                    }
                }
            }
        }
    };
    match o.watermark_pos.as_str() {
        "" | "bottom-right" => stamp(w - tw - pad, h - th - pad),
        "center" => stamp((w - tw) / 2, (h - th) / 2),
        "tiled" => {
            for y in (pad..=h - th).step_by((3 * th) as _) {
                for x in (pad..=w - tw).step_by((tw + 12 * s) as _) {
                    stamp(x, y)
                }
            }
        }
        _ => return Err("invalid watermark position".into()),
    }
    Ok(())
}
pub fn encode(m: &Img, f: &str, q: i64) -> Result<Vec<u8>> {
    if !valid(m.width(), m.height()) {
        return Err("invalid image dimensions".into());
    }
    if !(1..=100).contains(&q) {
        return Err("quality must be 1–100".into());
    }
    match f {
        "bmp" => Ok(bmp::encode(m)),
        "png" => Ok(png::encode(m)),
        "jpeg" => {
            let mut rgb = Vec::with_capacity(m.len() / 4 * 3);
            for p in m.pixels() {
                for v in &p.0[..3] {
                    rgb.push(
                        ((65535 - 257 * p[3] as u32 + *v as u32 * 257 * p[3] as u32 / 255) >> 8)
                            as u8,
                    )
                }
            }
            Ok(jpeg::encode(
                &rgb,
                m.width() as usize,
                m.height() as usize,
                q as u32,
            ))
        }
        "gif" => animation::single(m),
        _ => Err("unsupported output format".into()),
    }
}
