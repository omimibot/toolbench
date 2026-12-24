use crate::convert::{self, Result};
use std::io::Write;
mod doc;
mod inspect;
pub use doc::*;
pub use inspect::*;
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub page_size: String,
    pub orientation: String,
    pub margin_pt: i64,
    pub fit_mode: String,
    pub strip_metadata: bool,
    pub quality: Option<i64>,
    pub width: i64,
    pub height: i64,
}
// Text pages round the same point dimensions to their integer layout grid.
const A4: (f64, f64) = (595.28, 841.89);
const LETTER: (f64, f64) = (612., 792.);
struct Writer {
    buf: Vec<u8>,
    offsets: Vec<usize>,
}
impl Writer {
    fn new(first: usize, n: usize) -> Self {
        let mut w = Self {
            buf: b"%PDF-1.4\n".to_vec(),
            offsets: vec![0; first + n],
        };
        if first == 3 {
            w.buf.extend(b"%\xe2\xe3\xcf\xd3\n")
        }
        w.obj(1);
        w.buf.extend(b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        w.obj(2);
        write!(w.buf, "<< /Type /Pages /Count {n} /Kids [").expect("writing to memory cannot fail");
        for i in first..first + n {
            write!(w.buf, "{i} 0 R ").expect("writing to memory cannot fail")
        }
        w.buf.extend(b"] >>\nendobj\n");
        w
    }
    fn obj(&mut self, n: usize) {
        self.offsets[n] = self.buf.len();
        writeln!(self.buf, "{n} 0 obj").expect("writing to memory cannot fail")
    }
    fn stream(&mut self, attrs: &str, data: &[u8]) -> usize {
        let n = self.offsets.len();
        self.offsets.push(0);
        self.obj(n);
        writeln!(self.buf, "<< {attrs} /Length {} >>\nstream", data.len())
            .expect("writing to memory cannot fail");
        self.buf.extend(data);
        self.buf.extend(b"\nendstream\nendobj\n");
        n
    }
    fn finish(mut self) -> Vec<u8> {
        let start = self.buf.len();
        let n = self.offsets.len();
        writeln!(self.buf, "xref\n0 {n}\n0000000000 65535 f ")
            .expect("writing to memory cannot fail");
        for off in &self.offsets[1..] {
            writeln!(self.buf, "{off:010} 00000 n ").expect("writing to memory cannot fail")
        }
        writeln!(
            self.buf,
            "trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
        )
        .expect("writing to memory cannot fail");
        self.buf
    }
}
fn compress(b: &[u8]) -> Vec<u8> {
    convert::deflate::compress(b, false)
}
fn components(mut jpeg: &[u8]) -> Option<u8> {
    jpeg = jpeg.get(2..)?;
    while jpeg.first() == Some(&255) {
        jpeg = jpeg.strip_prefix(&[255])?;
        if jpeg.first() == Some(&255) {
            continue;
        }
        if matches!(jpeg.first(), Some(0xc0..=0xc3)) {
            return jpeg.get(8).copied();
        }
        let size = u16::from_be_bytes(jpeg.get(1..3)?.try_into().ok()?) as usize;
        jpeg = jpeg.get(size + 1..)?
    }
    None
}
pub fn stitch(images: &[Vec<u8>], o: Options) -> Result<Vec<u8>> {
    if !(1..=50).contains(&images.len()) {
        return Err("select 1–50 images".into());
    }
    if !(0..=72).contains(&o.margin_pt) {
        return Err("PDF margin must be 0–72 points".into());
    }
    if !(1..=100).contains(&o.quality.unwrap_or(90))
        || !matches!(o.page_size.as_str(), "" | "auto" | "fit" | "letter" | "a4")
        || !matches!(
            o.orientation.as_str(),
            "" | "auto" | "portrait" | "landscape"
        )
        || !matches!(o.fit_mode.as_str(), "" | "contain" | "fill")
    {
        return Err("invalid PDF options".into());
    }
    let resize = convert::Options {
        width: o.width,
        height: o.height,
        preserve_aspect: true,
        ..Default::default()
    };
    let mut budget = convert::Budget::default();
    for (i, b) in images.iter().enumerate() {
        budget
            .reserve(b, &resize)
            .map_err(|e| format!("image {}: {e}", i + 1))?;
    }
    let mut w = Writer::new(3, images.len());
    for (i, b) in images.iter().enumerate() {
        let (m, oriented) =
            convert::decode_oriented(b, &resize).map_err(|e| format!("image {}: {e}", i + 1))?;
        let (x, y) = m.dimensions();
        let mut attrs =
            format!("/Type /XObject /Subtype /Image /Width {x} /Height {y} /BitsPerComponent 8");
        let img = if b.starts_with(&[255, 216]) {
            let channels = components(b);
            let reencode = oriented
                || o.strip_metadata
                || o.quality.is_some()
                || o.width != 0
                || o.height != 0
                || !matches!(channels, Some(1 | 3));
            let space = if !reencode && channels == Some(1) {
                "Gray"
            } else {
                "RGB"
            };
            let encoded;
            let bytes = if reencode {
                encoded = convert::encode(&m, "jpeg", o.quality.unwrap_or(90))?;
                &encoded
            } else {
                b
            };
            w.stream(
                &format!("{attrs} /ColorSpace /Device{space} /Filter /DCTDecode"),
                bytes,
            )
        } else {
            let mut rgb = Vec::with_capacity(m.len() / 4 * 3);
            for p in m.pixels() {
                rgb.extend(&p.0[..3])
            }
            if m.pixels().any(|p| p[3] != 255) {
                let alpha: Vec<_> = m.pixels().map(|p| p[3]).collect();
                let mask = w.stream(
                    &format!("{attrs} /ColorSpace /DeviceGray /Filter /FlateDecode"),
                    &compress(&alpha),
                );
                attrs += &format!(" /SMask {mask} 0 R")
            }
            w.stream(
                &format!("{attrs} /ColorSpace /DeviceRGB /Filter /FlateDecode"),
                &compress(&rgb),
            )
        };
        let margin = o.margin_pt as f64;
        let (mut a, mut h) = (x as f64, y as f64);
        let (mut pw, mut ph) = match o.page_size.as_str() {
            "a4" => A4,
            "letter" => LETTER,
            _ => (a + 2. * margin, h + 2. * margin),
        };
        if (o.orientation == "landscape" || o.orientation != "portrait" && x > y) != (pw > ph) {
            std::mem::swap(&mut pw, &mut ph)
        }
        let (cw, ch) = (pw - 2. * margin, ph - 2. * margin);
        let scale = if o.fit_mode == "fill" {
            (cw / a).max(ch / h)
        } else {
            (cw / a).min(ch / h)
        };
        a *= scale;
        h *= scale;
        let content=w.stream("",format!("q {margin:.6} {margin:.6} {cw:.6} {ch:.6} re W n {a:.6} 0 0 {h:.6} {:.6} {:.6} cm /Im Do Q",(pw-a)/2.,(ph-h)/2.).as_bytes());
        w.obj(i + 3);
        writeln!(w.buf,"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.6} {ph:.6}] /Resources << /XObject << /Im {img} 0 R >> >> /Contents {content} 0 R >>\nendobj").expect("writing to memory cannot fail")
    }
    Ok(w.finish())
}
