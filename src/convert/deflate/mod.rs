//! Deterministic RFC 1951 output for Go 1.27 Studio exports. Block boundaries,
//! hash-chain choices and Huffman ties affect byte_delta and PDF offsets.
//! Based on Go compress/flate, Copyright The Go Authors, see ../LICENSE-Go.
mod huffman;
mod matches;
use huffman::{canonical, header, tree, Code};
const LENGTHS: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const DISTANCES: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    buffer: usize,
    len: u8,
}
impl Bits {
    fn size(&self) -> usize {
        self.bytes.len() * 8 + self.len as usize
    }
    fn write(&mut self, bits: usize, n: u8) {
        self.buffer |= bits << self.len;
        self.len += n;
        while self.len >= 8 {
            self.bytes.push(self.buffer as u8);
            self.buffer >>= 8;
            self.len -= 8
        }
    }
    fn code(&mut self, c: Code) {
        debug_assert!(c.len > 0);
        self.write(c.value as _, c.len)
    }
    fn stored(&mut self, data: &[u8]) {
        self.write(0, 3);
        self.write(0, (8 - self.len) % 8);
        let size = data.len() as u16;
        self.bytes.extend(size.to_le_bytes());
        self.bytes.extend((!size).to_le_bytes());
        self.bytes.extend(data)
    }
}
enum Token {
    Literal(u8),
    Copy(u16, u16),
}
fn symbol(table: &[usize], v: u16) -> (usize, usize, u8) {
    let i = table.partition_point(|&n| n <= v as usize) - 1;
    let n = if table.len() == 29 {
        if i == 28 {
            0
        } else {
            (i / 4).saturating_sub(1)
        }
    } else {
        (i / 2).saturating_sub(1)
    };
    (i, v as usize - table[i], n as u8)
}
struct Tables {
    lit: Vec<Code>,
    dist: Vec<Code>,
    header: usize,
    only: bool,
}
fn cost(tree: &[Code], hist: &[usize]) -> Option<usize> {
    let mut sum = 0;
    for (i, &n) in hist.iter().enumerate() {
        if n != 0 {
            let c = tree.get(i)?;
            if c.len == 0 {
                return None;
            }
            sum += n * c.len as usize
        }
    }
    Some(sum)
}
fn estimate(hist: &[usize], total: usize) -> f32 {
    hist.iter()
        .filter(|&&n| n != 0)
        .map(|&n| {
            let ratio = n as f32 / total as f32;
            let u = f32::from_bits((ratio.to_bits() & 0x7fffff) | (127 << 23));
            let log = ((ratio.to_bits() >> 23) as i32 - 128) as f32
                + ((-0.34484842 * u + 2.0246658) * u - 0.6748776);
            (-log).clamp(1., 15.) * n as f32
        })
        .sum()
}
fn end(out: &mut Bits, previous: &mut Option<Tables>) {
    if let Some(t) = previous.take() {
        out.code(t.lit[256])
    }
}
fn block(
    out: &mut Bits,
    previous: &mut Option<Tables>,
    data: &[u8],
    mut tokens: Vec<Token>,
    last: bool,
) {
    let store = |out: &mut Bits, previous: &mut Option<Tables>| {
        end(out, previous);
        out.stored(data)
    };
    if data.len() <= 32 || data.len() >= 128 && tokens.is_empty() {
        return store(out, previous);
    }
    let only = data.len() < 128 || tokens.len() > data.len() - (data.len() >> 4);
    if only {
        tokens = data.iter().copied().map(Token::Literal).collect()
    }
    let mut lit = vec![0; 286];
    let mut dist = vec![0; 30];
    let mut extra = 0;
    for token in &tokens {
        match *token {
            Token::Literal(v) => lit[v as usize] += 1,
            Token::Copy(len, off) => {
                let (l, _, a) = symbol(&LENGTHS, len);
                let (d, _, b) = symbol(&DISTANCES, off);
                lit[257 + l] += 1;
                dist[d] += 1;
                extra += (a + b) as usize
            }
        }
    }
    if only && data.len() > 1024 {
        let avg = data.len() as f64 / 256.;
        if lit[..256]
            .iter()
            .map(|&x| (x as f64 - avg).powi(2))
            .sum::<f64>()
            < (2 * data.len()) as f64
        {
            return store(out, previous);
        }
    }
    lit[256] = 1;
    while lit.last() == Some(&0) {
        lit.pop();
    }
    while dist.last() == Some(&0) {
        dist.pop();
    }
    if dist.is_empty() {
        dist.push(1)
    }
    let stored = (data.len() + 5) * 8;
    let lt = tree(&lit, 15);
    let dt = tree(&dist, 15);
    let head = header(&lt, &dt);
    let literal_cost = cost(&lt, &lit).expect("tree covers its own frequencies");
    let dynamic = head.size()
        + literal_cost
        + cost(&dt, &dist).expect("tree covers its own frequencies")
        + extra;
    let fixed_size = if !only && tokens.len() + usize::from(last) < 250 {
        3 + lit
            .iter()
            .enumerate()
            .map(|(i, n)| {
                n * match i {
                    0..=143 | 280.. => 8,
                    144..=255 => 9,
                    _ => 7,
                }
            })
            .sum::<usize>()
            + 5 * dist.iter().sum::<usize>()
            + extra
    } else {
        usize::MAX
    };
    let mut reuse = false;
    if only {
        let estimated = literal_cost + previous.as_ref().map_or(560, |t| t.header);
        let estimated = estimated + (estimated >> 7);
        if stored <= estimated {
            return store(out, previous);
        }
        reuse = previous
            .as_ref()
            .is_some_and(|p| cost(&p.lit, &lit[..256]).is_some_and(|n| n <= estimated))
    } else if let Some(p) = previous.as_ref().filter(|p| !p.only) {
        if let (Some(l), Some(d)) = (cost(&p.lit, &lit), cost(&p.dist, &dist)) {
            let n = tokens.len() + usize::from(last);
            let estimated = p.header
                + extra
                + (estimate(&lit[..256], n)
                    + 15.
                    + estimate(&lit[257..], n)
                    + estimate(&dist, dist.iter().sum())) as usize;
            reuse = l + d + extra <= estimated + (estimated >> 7) + p.lit[256].len as usize;
        }
    }
    if !reuse {
        end(out, previous);
        if !only && stored <= dynamic.min(fixed_size) {
            return store(out, previous);
        }
        if fixed_size <= dynamic {
            out.write(2, 3);
            let lengths: Vec<_> = (0..288)
                .map(|i| match i {
                    0..=143 | 280.. => 8,
                    144..=255 => 9,
                    _ => 7,
                })
                .collect();
            *previous = Some(Tables {
                lit: canonical(&lengths),
                dist: canonical(&[5; 32]),
                header: 0,
                only: false,
            })
        } else {
            for &b in &head.bytes {
                out.write(b as usize, 8)
            }
            out.write(head.buffer, head.len);
            *previous = Some(Tables {
                lit: lt,
                dist: dt,
                header: head.size(),
                only,
            });
        }
    }
    let t = previous
        .as_ref()
        .expect("block installed or reused coding tables");
    for token in tokens {
        match token {
            Token::Literal(v) => out.code(t.lit[v as usize]),
            Token::Copy(len, off) => {
                let (l, a, x) = symbol(&LENGTHS, len);
                let (d, b, y) = symbol(&DISTANCES, off);
                out.code(t.lit[257 + l]);
                out.write(a, x);
                out.code(t.dist[d]);
                out.write(b, y)
            }
        }
    }
    if last || t.header == 0 {
        end(out, previous)
    }
}
pub fn compress(data: &[u8], zip: bool) -> Vec<u8> {
    let mut m = matches::Matcher::new(zip);
    let mut out = Bits::default();
    if !zip {
        out.bytes.extend([120, 156])
    }
    let mut previous = None;
    for start in (0..data.len()).step_by(65535) {
        let end = (start + 65535).min(data.len());
        let tokens = m.tokens(&data[..end], start);
        block(
            &mut out,
            &mut previous,
            &data[start..end],
            tokens,
            end == data.len(),
        )
    }
    // Final fixed block with an empty payload and a seven-bit EOB.
    out.write(3, 10);
    out.write(0, (8 - out.len) % 8);
    if !zip {
        out.bytes.extend(adler2::adler32_slice(data).to_be_bytes())
    }
    out.bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn block_boundaries() {
        let mut data = vec![];
        for len in [
            0, 1, 32, 33, 127, 128, 129, 258, 261, 65534, 65535, 65536, 131070, 400000,
        ] {
            data.resize(len, 42);
            for zip in [false, true] {
                let compressed = compress(&data, zip);
                let mut decoded = vec![];
                if zip {
                    flate2::read::DeflateDecoder::new(&compressed[..])
                        .read_to_end(&mut decoded)
                        .expect("block boundaries fixture")
                } else {
                    flate2::read::ZlibDecoder::new(&compressed[..])
                        .read_to_end(&mut decoded)
                        .expect("block boundaries fixture")
                };
                assert_eq!(decoded, data);
            }
            for (i, v) in data.iter_mut().enumerate() {
                *v = (i * i + i / 11) as u8
            }
        }
    }
}
