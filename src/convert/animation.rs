use super::*;
use gif::{Encoder, Frame, Repeat};
// GIF LZW, with the same clear-code boundary as compress/lzw. The
// palette is 8 bits even when a frame uses just a few indices.
fn indexed(w: u16, h: u16, pixels: &[u8], transparent: Option<u8>) -> Frame<'static> {
    let mut data = vec![8];
    let (mut bits, mut used) = (0u32, 0);
    let mut emit = |code: u32, width: u32| {
        bits |= code << used;
        used += width;
        while used >= 8 {
            data.push(bits as u8);
            bits >>= 8;
            used -= 8
        }
    };
    let mut dict = std::collections::HashMap::with_capacity(4096);
    let (mut high, mut width) = (257u32, 9u32);
    emit(256, width);
    let mut prefix = pixels[0] as u32;
    for next in pixels[1..].iter().copied().map(Some).chain([None]) {
        if let Some(byte) = next {
            if let Some(&code) = dict.get(&(prefix, byte)) {
                prefix = code;
                continue;
            }
        }
        emit(prefix, width);
        high += 1;
        if high == 1 << width {
            width += 1
        }
        if high == 4095 {
            emit(256, width);
            dict.clear();
            high = 257;
            width = 9
        } else if let Some(byte) = next {
            dict.insert((prefix, byte), high);
        }
        prefix = next.unwrap_or_default() as u32;
    }
    emit(257, width);
    emit(0, 7);
    Frame {
        width: w,
        height: h,
        transparent,
        dispose: gif::DisposalMethod::Any,
        buffer: data.into(),
        ..Default::default()
    }
}
pub(super) fn single(m: &Img) -> Result<Vec<u8>> {
    let mut palette = vec![0; 3];
    for i in 0..216 {
        palette.extend([i / 36 * 51, i / 6 % 6 * 51, i % 6 * 51])
    }
    let level = |v: u8| ((v as u16 + 25) / 51) as u8;
    let pixels = m
        .pixels()
        .map(|p| {
            if p[3] < 128 {
                0
            } else {
                1 + 36 * level(p[0]) + 6 * level(p[1]) + level(p[2])
            }
        })
        .collect::<Vec<_>>();
    let (w, h) = (m.width() as u16, m.height() as u16);
    let mut b = vec![];
    Encoder::new(&mut b, w, h, &palette)
        .map_err(err)?
        .write_lzw_pre_encoded_frame(&indexed(w, h, &pixels, Some(0)))
        .map_err(err)?;
    b[10] = 0x87; // 256 entries, zero color-resolution bits
    Ok(b)
}
fn plan9() -> [[u8; 3]; 256] {
    std::array::from_fn(|i| {
        let r = i / 64;
        let v = i / 16 % 4;
        let gb = (i + 16 + r - v) % 16;
        let c = [r, gb / 4, gb % 4];
        let d = c[0].max(c[1]).max(c[2]);
        c.map(|x| (x * 17 * (4 * d + v)).checked_div(d).unwrap_or(17 * v) as u8)
    })
}
fn dither(m: &Img, w: u32, h: u32, palette: &[[u8; 3]]) -> Vec<u8> {
    let mut out = vec![0; (w * h) as usize];
    let mut row = vec![[0i32; 3]; m.width() as usize + 2];
    let mut next = row.clone();
    for (y, line) in m.rows().enumerate() {
        for (x, p) in line.enumerate() {
            let c: [i32; 3] = std::array::from_fn(|j| {
                (p[j] as i32 * 257 * p[3] as i32 / 255 + row[x + 1][j] / 16).clamp(0, 65535)
            });
            let mut best = u32::MAX;
            let mut index = 0;
            for (i, color) in palette.iter().enumerate() {
                let mut dist = 0;
                for j in 0..3 {
                    dist += (c[j] - color[j] as i32 * 257).unsigned_abs().pow(2) >> 2
                }
                if dist < best {
                    best = dist;
                    index = i;
                    if best == 0 {
                        break;
                    }
                }
            }
            out[(y + (h - m.height()) as usize / 2) * w as usize
                + x
                + (w - m.width()) as usize / 2] = index as u8;
            for j in 0..3 {
                let e = c[j] - palette[index][j] as i32 * 257;
                row[x + 2][j] += 7 * e;
                next[x][j] += 3 * e;
                next[x + 1][j] += 5 * e;
                next[x + 2][j] += e
            }
        }
        std::mem::swap(&mut row, &mut next);
        next.fill([0; 3])
    }
    out
}
pub fn animated(
    frames: &[Vec<u8>],
    delay: i64,
    count: i64,
    width: i64,
    height: i64,
) -> Result<Vec<u8>> {
    if !(2..=30).contains(&frames.len())
        || !(20..=5000).contains(&delay)
        || !(0..=65535).contains(&count)
        || !(1..=1280).contains(&width)
        || !(1..=1280).contains(&height)
    {
        return Err(
            "GIF needs 2–30 frames, 20–5000 ms delay, 0–65535 repeats and dimensions of 1–1280 px"
                .into(),
        );
    }
    let (mut w, mut h) = (0, 0);
    let mut opts = vec![];
    let mut budget = Budget::default();
    for (i, b) in frames.iter().enumerate() {
        let (a, c) = inspect(b).map_err(|e| format!("frame {}: {e}", i + 1))?;
        let o = Options {
            width: width.min(a.into()),
            height: height.min(c.into()),
            preserve_aspect: true,
            ..Default::default()
        };
        let (x, y) = budget.reserve(b, &o)?;
        w = w.max(x);
        h = h.max(y);
        opts.push(o)
    }
    if (w * h) as usize * frames.len() > 25_000_000 {
        return Err("animation exceeds 25 million output pixels".into());
    }
    let palette = plan9();
    let mut buf = vec![];
    let mut enc = Encoder::new(&mut buf, w as _, h as _, &[]).map_err(err)?;
    enc.set_repeat(if count == 0 {
        Repeat::Infinite
    } else {
        Repeat::Finite(count as _)
    })
    .map_err(err)?;
    for (i, (b, o)) in frames.iter().zip(opts).enumerate() {
        let pixels = dither(
            &decode(b, &o).map_err(|e| format!("frame {}: {e}", i + 1))?,
            w,
            h,
            &palette,
        );
        let mut frame = indexed(w as _, h as _, &pixels, None);
        frame.palette = Some(palette.as_flattened().to_vec());
        frame.delay = ((delay + 5) / 10) as _;

        enc.write_lzw_pre_encoded_frame(&frame).map_err(err)?
    }
    drop(enc);
    // gif emits two padded global entries for an empty palette.
    buf[10] = 0;
    buf.drain(13..19);
    Ok(buf)
}
