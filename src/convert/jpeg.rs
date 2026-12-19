//! Baseline JPEG, YCbCr 4:2:0. The fixed point transform follows Go's
//! image/jpeg (Copyright 2025 The Go Authors, see LICENSE-Go).
// JPEG Annex K quantization and Huffman tables in wire order.
const QUANT: [[u8; 64]; 2] = [
    [
        16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35,
        37, 29, 40, 58, 51, 61, 60, 57, 51, 56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80,
        109, 81, 87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103, 99,
    ],
    [
        17, 18, 18, 24, 21, 24, 47, 26, 26, 47, 99, 66, 56, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];
const HUFFMAN: [u8; 416] = [
    0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 0,
    2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81,
    97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114,
    130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68, 69,
    70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115,
    116, 117, 118, 119, 120, 121, 122, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149,
    150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182,
    183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215,
    216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 241, 242, 243, 244, 245, 246,
    247, 248, 249, 250, 1, 0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7,
    8, 9, 10, 11, 17, 0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33,
    49, 6, 18, 65, 81, 7, 97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82,
    240, 21, 98, 114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53,
    54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100,
    101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134,
    135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167,
    168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200,
    201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233,
    234, 242, 243, 244, 245, 246, 247, 248, 249, 250,
];
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
type Block = [i64; 64];
// Loeffler 1D transform. Keep 18 fractional bits between passes.
fn transform([a, b, c, d, e, f, g, h]: [i64; 8], column: bool) -> [i64; 8] {
    let [c1, s1, c3, s3, c6, s6] = if column {
        [257107, 51142, 217965, 145639, 141871, 342508]
    } else {
        [16069, 3196, 13623, 9102, 8867, 21407]
    };
    let rotate = |x: i64, y: i64, cos: i64, sin: i64| {
        let shift = if column { 0 } else { 14 };
        let (x, y) = (x >> shift, y >> shift);
        (x * cos + y * sin, y * cos - x * sin)
    };
    let scale = |x: i64| {
        if column {
            (x >> 12) * 5793
        } else {
            (x >> 14) * 23170
        }
    };
    let (u, v) = rotate(d - e, a - h, c3, s3);
    let (w, z) = rotate(c - f, b - g, c1, s1);
    let (p, q) = rotate(b + g - c - f, a + h - d - e, c6, s6);
    let (l, r) = (a + h + d + e, b + g + c + f);
    let (mut dc, mut mid) = (l + r, l - r);
    if column {
        dc = (dc - 1024) << 18;
        mid <<= 18
    }
    let out = [
        dc,
        v + w + u + z,
        p,
        scale(v - w),
        mid,
        scale(u - z),
        q,
        v + w - u - z,
    ];
    if column {
        out
    } else {
        out.map(|x| (x + 131072) >> 18)
    }
}
fn dct(block: &mut Block) {
    for i in 0..8 {
        let col = transform(std::array::from_fn(|j| block[j * 8 + i]), true);
        for (j, v) in col.into_iter().enumerate() {
            block[j * 8 + i] = v
        }
    }
    for row in block.as_chunks_mut::<8>().0 {
        *row = transform(*row, false)
    }
}
type Table = [(u32, u32); 256];
fn tables() -> Vec<Table> {
    let mut bytes = &HUFFMAN[..];
    let mut tables = vec![[(0, 0); 256]; 4];
    for table in &mut tables {
        let mut code = 0;
        let mut pos = 17;
        for bits in 1..=16 {
            for _ in 0..bytes[bits] {
                table[bytes[pos] as usize] = (code, bits as u32);
                code += 1;
                pos += 1
            }
            code *= 2
        }
        bytes = &bytes[pos..];
    }
    tables
}
struct Encoder {
    bytes: Vec<u8>,
    bits: u32,
    len: u32,
    quant: [[u8; 64]; 2],
    codes: Vec<Table>,
    prev: [i64; 3],
}
impl Encoder {
    fn emit(&mut self, (bits, n): (u32, u32)) {
        self.bits = (self.bits << n) | bits;
        self.len += n;
        while self.len >= 8 {
            self.len -= 8;
            let b = (self.bits >> self.len) as u8;
            self.bytes.push(b);
            if b == 255 {
                self.bytes.push(0)
            }
        }
    }
    fn value(&mut self, table: usize, run: usize, x: i64) {
        let n = x.unsigned_abs().ilog2() + 1;
        self.emit(self.codes[table][run * 16 + n as usize]);
        self.emit((((if x < 0 { x - 1 } else { x }) as u32) & ((1 << n) - 1), n))
    }
    fn block(&mut self, mut block: Block, component: usize) {
        dct(&mut block);
        let q = component.min(1);
        let ac = 2 * q + 1;
        let mut run = 0;
        for (i, &j) in ZIGZAG.iter().enumerate() {
            let divisor = 8 * self.quant[q][i] as i64;
            let x = (block[j] + block[j].signum() * (divisor / 2)) / divisor;
            if i == 0 {
                let delta = x - self.prev[component];
                self.prev[component] = x;
                if delta == 0 {
                    self.emit(self.codes[2 * q][0])
                } else {
                    self.value(2 * q, 0, delta)
                }
            } else if x == 0 {
                run += 1
            } else {
                while run >= 16 {
                    self.emit(self.codes[ac][240]);
                    run -= 16
                }
                self.value(ac, run, x);
                run = 0
            }
        }
        if run > 0 {
            self.emit(self.codes[ac][0])
        }
    }
}
pub fn encode(rgb: &[u8], width: usize, height: usize, quality: u32) -> Vec<u8> {
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - 2 * quality
    };
    let quant = QUANT.map(|t| t.map(|x| ((scale * x as u32 + 50) / 100).clamp(1, 255) as u8));
    let mut bytes = vec![255, 216, 255, 219, 0, 132];
    for (i, q) in quant.iter().enumerate() {
        bytes.push(i as u8);
        bytes.extend(q)
    }
    bytes.extend([255, 192, 0, 17, 8]);
    bytes.extend((height as u16).to_be_bytes());
    bytes.extend((width as u16).to_be_bytes());
    bytes.extend([3, 1, 34, 0, 2, 17, 1, 3, 17, 1, 255, 196, 1, 162]);
    bytes.extend(HUFFMAN);
    bytes.extend([255, 218, 0, 12, 3, 1, 0, 2, 17, 3, 17, 0, 63, 0]);
    let mut enc = Encoder {
        bytes,
        bits: 0,
        len: 0,
        quant,
        codes: tables(),
        prev: [0; 3],
    };
    for y in (0..height).step_by(16) {
        for x in (0..width).step_by(16) {
            let mut blocks = [[0; 64]; 6];
            for j in 0..16 {
                for i in 0..16 {
                    let k = 3 * ((y + j).min(height - 1) * width + (x + i).min(width - 1));
                    let (r, g, b) = (rgb[k] as i64, rgb[k + 1] as i64, rgb[k + 2] as i64);
                    blocks[j / 8 * 2 + i / 8][j % 8 * 8 + i % 8] =
                        (19595 * r + 38470 * g + 7471 * b + 32768) >> 16;
                    let sub = j / 2 * 8 + i / 2;
                    blocks[4][sub] +=
                        ((-11056 * r - 21712 * g + 32768 * b + (257 << 15)) >> 16).clamp(0, 255);
                    blocks[5][sub] +=
                        ((32768 * r - 27440 * g - 5328 * b + (257 << 15)) >> 16).clamp(0, 255);
                }
            }
            for (i, block) in blocks.into_iter().enumerate() {
                if i < 4 {
                    enc.block(block, 0)
                } else {
                    enc.block(block.map(|v| (v + 2) >> 2), i - 3)
                }
            }
        }
    }
    enc.emit((127, 7));
    enc.bytes.extend([255, 217]);
    enc.bytes
}
