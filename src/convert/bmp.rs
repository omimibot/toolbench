use super::*;
const BAD: &str = "invalid or unsupported BMP";
fn field(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().expect("four-byte BMP header field"))
}
pub fn inspect(b: &[u8]) -> Result<(u32, u32)> {
    if b.len() < 54
        || field(b, 14) != 40
        || !matches!(field(b, 26), 0x180001 | 0x200001)
        || field(b, 30) != 0
    {
        return Err(BAD.into());
    }
    let (w, h) = (field(b, 18), (field(b, 22) as i32).unsigned_abs());
    if !valid(w, h) {
        return Err(BAD.into());
    }
    let size = h * ((w * (b[28] / 8) as u32 + 3) & !3);
    let off = field(b, 10);
    if off < 54
        || off.checked_add(size) != Some(field(b, 2))
        || field(b, 2) as usize > MAX
        || field(b, 34) != 0 && field(b, 34) != size
    {
        return Err(BAD.into());
    }
    Ok((w, h))
}
pub fn decode(b: &[u8]) -> Result<Img> {
    let (w, h) = inspect(b)?;
    if b.len() < field(b, 2) as usize {
        return Err("unexpected EOF".into());
    }
    let step = (b[28] / 8) as u32;
    let stride = (w * step + 3) & !3;
    Ok(Img::from_fn(w, h, |x, y| {
        let row = if b[25] >= 128 { y } else { h - 1 - y };
        let i = (field(b, 10) + row * stride + x * step) as usize;
        Rgba([
            b[i + 2],
            b[i + 1],
            b[i],
            if step == 4 { b[i + 3] } else { 255 },
        ])
    }))
}
pub fn encode(m: &Img) -> Vec<u8> {
    let (w, h) = m.dimensions();
    let step = if m.pixels().all(|p| p[3] == 255) {
        3
    } else {
        4
    };
    let stride = (w * step + 3) & !3;
    let mut b = vec![0; (54 + h * stride) as usize];
    b[..2].copy_from_slice(b"BM");
    for (i, v) in [
        (2, 54 + h * stride),
        (10, 54),
        (14, 40),
        (18, w),
        (22, h),
        (26, 1 + (step << 19)),
        (34, h * stride),
    ] {
        b[i..i + 4].copy_from_slice(&v.to_le_bytes())
    }
    for (x, y, p) in m.enumerate_pixels() {
        let i = (54 + (h - 1 - y) * stride + x * step) as usize;
        b[i..i + step as usize].copy_from_slice(&[p[2], p[1], p[0], p[3]][..step as usize])
    }
    b
}
