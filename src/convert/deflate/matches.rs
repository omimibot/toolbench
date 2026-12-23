//! Two hash tables for short and long matches, following Go 1.27's
//! compress/flate levels 5 (ZIP) and 6 (zlib). See ../LICENSE-Go.
use super::Token;
const NONE: usize = usize::MAX;
const WINDOW: usize = 32768;
pub struct Matcher {
    short: Vec<usize>,
    long: Vec<[usize; 2]>,
    zip: bool,
}
fn short(b: &[u8], p: usize) -> usize {
    (u32::from_le_bytes(b[p..p + 4].try_into().expect("four-byte match window"))
        .wrapping_mul(2654435761)
        >> 17) as usize
}
fn long(b: &[u8], p: usize) -> usize {
    ((u64::from_le_bytes(b[p..p + 8].try_into().expect("eight-byte match window")) << 8)
        .wrapping_mul(58295818150454627)
        >> 49) as usize
}
fn length(b: &[u8], p: usize, t: usize, limit: usize) -> usize {
    if t >= p || p - t >= WINDOW {
        return 0;
    }
    let max = limit.min(b.len() - p);
    let mut n = 0;
    while n < max && b[p + n] == b[t + n] {
        n += 1
    }
    n
}
impl Matcher {
    pub fn new(zip: bool) -> Self {
        Self {
            short: vec![NONE; 32768],
            long: vec![[NONE; 2]; 32768],
            zip,
        }
    }
    fn insert(&mut self, b: &[u8], p: usize, also_short: bool) {
        if also_short {
            self.short[short(b, p)] = p
        }
        let entry = &mut self.long[long(b, p)];
        *entry = [p, entry[0]]
    }
    fn update(&mut self, b: &[u8], next: usize, end: usize, len: usize) {
        if self.zip {
            if end >= b.len() - 11 {
                return;
            }
            let start = end - len + 1;
            self.insert(b, start, true);
            self.insert(b, start + 1, false);
            self.short[short(b, start + 2)] = start + 2;
            for i in (start + 4..end - 1).step_by(3) {
                self.insert(b, i, false);
                self.short[short(b, i + 1)] = i + 1
            }
            self.insert(b, end - 1, true)
        } else if end >= b.len() - 11 {
            for i in (next + 1..b.len() - 8).step_by(2) {
                self.insert(b, i, true)
            }
        } else {
            for i in (next + 1..end - 1).step_by(2) {
                self.insert(b, i, true);
                self.insert(b, i + 1, false)
            }
        }
    }
    pub fn tokens(&mut self, b: &[u8], start: usize) -> Vec<Token> {
        let mut out = Vec::new();
        if b.len() - start < 128 {
            return out;
        }
        let mut pos = start;
        let mut emit = start;
        let mut repeat = 1;
        let limit = b.len() - 11;
        while pos < limit {
            let next = pos + 1 + ((pos - emit) >> if self.zip { 6 } else { 7 });
            if next > limit {
                break;
            }
            let small = self.short[short(b, pos)];
            let candidates = self.long[long(b, pos)];
            self.insert(b, pos, true);
            let mut t = NONE;
            let mut n = 3;
            for candidate in candidates {
                let size = length(b, pos, candidate, 258);
                if size > n {
                    n = size;
                    t = candidate
                }
            }
            if t != NONE {
                self.insert(b, next, true)
            } else {
                n = length(b, pos, small, 258);
                if n < 4 {
                    pos = next;
                    continue;
                }
                t = small;
                let ahead = self.long[long(b, next)];
                self.insert(b, next, true);
                let repeated = pos + 1 - repeat;
                let size = if self.zip {
                    0
                } else {
                    length(b, pos + 1, repeated, 258)
                };
                if size > n {
                    pos += 1;
                    t = repeated;
                    n = size
                } else {
                    for candidate in ahead {
                        let size = length(b, next, candidate, 258);
                        if size > n {
                            pos = next;
                            t = candidate;
                            n = size
                        }
                    }
                }
            }
            if n == 258 {
                n = length(b, pos, t, usize::MAX)
            }
            if pos + n < limit && (!self.zip || n < 30) {
                let candidates = self.long[long(b, pos + n)];
                let p = pos + 2;
                for &candidate in &candidates[..if self.zip { 1 } else { 2 }] {
                    if let Some(other) = candidate.checked_sub(n - 2) {
                        let size = length(b, p, other, usize::MAX);
                        if size > n {
                            pos = p;
                            t = other;
                            n = size
                        }
                    }
                }
            }
            while pos > emit && t > 0 && b[pos - 1] == b[t - 1] {
                pos -= 1;
                t -= 1;
                n += 1
            }
            out.extend(b[emit..pos].iter().copied().map(Token::Literal));
            repeat = pos - t;
            let mut left = n;
            while left > 0 {
                let len = match left {
                    262.. => 258,
                    259..=261 => 255,
                    _ => left,
                };
                out.push(Token::Copy(len as u16, repeat as u16));
                left -= len
            }
            emit = pos + n;
            pos = emit.max(next + 1);
            self.update(b, next, pos, n);
        }
        if !out.is_empty() {
            out.extend(b[emit..].iter().copied().map(Token::Literal))
        }
        out
    }
}
