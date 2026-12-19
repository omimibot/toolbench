use super::{deflate, Img};
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    out.extend(crc32fast::hash(&out[start..]).to_be_bytes())
}
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let x = b as i32 - c as i32;
    let y = a as i32 - c as i32;
    let z = (x + y).abs();
    if x.abs() <= y.abs() && x.abs() <= z {
        a
    } else if y.abs() <= z {
        b
    } else {
        c
    }
}
pub fn encode(m: &Img) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let opaque = m.pixels().all(|p| p[3] == 255);
    let step = if opaque { 3 } else { 4 };
    let mut header = m.width().to_be_bytes().to_vec();
    header.extend(m.height().to_be_bytes());
    header.extend([8, if opaque { 2 } else { 6 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    let width = m.width() as usize * step;
    let mut prev = vec![0u8; width + step];
    let mut row = prev.clone();
    let mut raw = Vec::with_capacity((width + 1) * m.height() as usize);
    let mut filtered = vec![0u8; width];
    for line in m.rows() {
        for (p, dst) in line.zip(row[step..].chunks_mut(step)) {
            dst.copy_from_slice(&p.0[..step])
        }
        // Minimize the sum of signed residual magnitudes, breaking ties in Go order.
        let start = raw.len();
        raw.resize(start + width + 1, 0);
        let mut best = usize::MAX;
        for mode in [2, 4, 0, 1, 3] {
            let mut score = 0;
            for (i, v) in filtered.iter_mut().enumerate() {
                let (a, b, c) = (row[i], prev[i + step], prev[i]);
                let prediction = match mode {
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    4 => paeth(a, b, c),
                    _ => 0,
                };
                *v = row[i + step].wrapping_sub(prediction);
                score += (*v as i8).unsigned_abs() as usize;
                if score >= best {
                    break;
                }
            }
            if score < best {
                best = score;
                raw[start] = mode;
                raw[start + 1..].copy_from_slice(&filtered)
            }
        }
        std::mem::swap(&mut prev, &mut row);
    }
    for data in deflate::compress(&raw, false).chunks(32768) {
        chunk(&mut out, b"IDAT", data)
    }
    chunk(&mut out, b"IEND", &[]);
    out
}
