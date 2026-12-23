use super::Bits;
#[derive(Clone, Copy, Default)]
pub struct Code {
    pub value: u16,
    pub len: u8,
}
// Length-limited package merge. On equal weights the reference selects
// a pair before a leaf and gives shorter codes to the higher symbols.
pub fn tree(freq: &[usize], depth: usize) -> Vec<Code> {
    let mut leaves: Vec<_> = freq
        .iter()
        .enumerate()
        .filter_map(|(i, &f)| (f > 0).then_some((f, i)))
        .collect();
    leaves.sort_unstable();
    let mut lengths = vec![0; freq.len()];
    if leaves.len() <= 2 {
        for (_, i) in leaves {
            lengths[i] = 1
        }
        return canonical(&lengths);
    }
    let mut levels = vec![leaves.clone()];
    for _ in 1..depth {
        let previous = levels.last().expect("levels starts with the leaves");
        let mut merged = Vec::with_capacity(2 * leaves.len());
        let mut i = 0;
        for [a, b] in previous.as_chunks::<2>().0 {
            let weight = a.0 + b.0;
            while i < leaves.len() && leaves[i].0 < weight {
                merged.push(leaves[i]);
                i += 1
            }
            merged.push((weight, usize::MAX))
        }
        merged.extend_from_slice(&leaves[i..]);
        levels.push(merged);
    }
    let mut count = 2 * leaves.len() - 2;
    for level in levels.iter().rev() {
        let mut next = 0;
        for &(_, i) in &level[..count] {
            if i == usize::MAX {
                next += 2
            } else {
                lengths[i] += 1
            }
        }
        count = next
    }
    canonical(&lengths)
}
pub fn canonical(lengths: &[u8]) -> Vec<Code> {
    let mut next = [0u16; 16];
    for &n in lengths {
        if n > 0 {
            next[n as usize] += 1
        }
    }
    let mut code = 0;
    for n in &mut next[1..] {
        let count = *n;
        *n = code;
        code = code.wrapping_add(count) << 1
    }
    lengths
        .iter()
        .map(|&len| {
            if len == 0 {
                return Code::default();
            }
            let v = &mut next[len as usize];
            let value = v.reverse_bits() >> (16 - len);
            *v += 1;
            Code { value, len }
        })
        .collect()
}
pub fn header(lit: &[Code], dist: &[Code]) -> Bits {
    let lengths: Vec<_> = lit.iter().chain(dist).map(|c| c.len).collect();
    let mut freq = [0; 19];
    let mut runs = vec![];
    let mut add = |code: usize, bits: usize, n: u8| {
        freq[code] += 1;
        runs.push((code, bits, n))
    };
    let mut i = 0;
    while i < lengths.len() {
        let size = lengths[i];
        let mut count = lengths[i..].iter().take_while(|&&v| v == size).count();
        i += count;
        if size == 0 {
            while count >= 11 {
                let n = count.min(138);
                add(18, n - 11, 7);
                count -= n
            }
            if count >= 3 {
                add(17, count - 3, 3);
                count = 0
            }
        } else {
            add(size as usize, 0, 0);
            count -= 1;
            while count >= 3 {
                let n = count.min(6);
                add(16, n - 3, 2);
                count -= n
            }
        }
        for _ in 0..count {
            add(size as usize, 0, 0)
        }
    }
    let codes = tree(&freq, 7);
    let order = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let n = order
        .iter()
        .rposition(|&i| freq[i] > 0)
        .expect("the end-of-block code has nonzero frequency")
        .max(3)
        + 1;
    let mut out = Bits::default();
    out.write(4, 3);
    out.write(lit.len() - 257, 5);
    out.write(dist.len() - 1, 5);
    out.write(n - 4, 4);
    for &i in &order[..n] {
        out.write(codes[i].len as usize, 3)
    }
    for (i, v, bits) in runs {
        out.code(codes[i]);
        out.write(v, bits)
    }
    out
}
