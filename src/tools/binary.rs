use super::*;
use flate2::read::{DeflateDecoder, MultiGzDecoder};
use std::{
    io::{Seek, SeekFrom},
    sync::LazyLock,
};

pub(super) fn hex(q: &Query) -> Result<Value> {
    let offset = q.n("offset") as usize;
    let len = match q.n("length") {
        0 => 16384,
        v => v as usize,
    };
    ensure!(
        offset <= 64 << 20 && (1..=16384).contains(&len),
        "invalid offset or length (1–16384 bytes)"
    );
    let page = |path: &str, data: &str, input: &str| -> Result<(Vec<u8>, usize)> {
        if !path.is_empty() {
            let mut f = regular(path)?;
            let size = f.seek(SeekFrom::End(0))?;
            ensure!(size <= 64 << 20, "file exceeds 64 MiB");
            f.seek(SeekFrom::Start(offset as u64))?;
            let mut b = vec![];
            f.take(len as u64).read_to_end(&mut b)?;
            return Ok((b, size as usize));
        }
        if !data.is_empty() {
            return base64_page(data, offset, len, 64 << 20);
        }
        let bytes = input.as_bytes();
        ensure!(bytes.len() <= 64 << 20, "input exceeds 64 MiB");
        Ok((
            bytes[offset.min(bytes.len())..(offset + len).min(bytes.len())].to_vec(),
            bytes.len(),
        ))
    };
    let (a, size) = page(q.s("path"), q.s("data"), q.s("input"))?;
    let mut out = String::new();
    for (i, row) in a.chunks(16).enumerate() {
        let h = row
            .iter()
            .map(|c| format!("{c:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        let ascii = row
            .iter()
            .map(|&c| {
                if (32..127).contains(&c) {
                    c as char
                } else {
                    '.'
                }
            })
            .collect::<String>();
        out.push_str(&format!("{:08x}: {h:<47}  {ascii}\n", offset + i * 16))
    }
    let mut m = json!({"output":out,"size":size,"offset":offset});
    let search = q.s("search");
    if !search.is_empty() {
        ensure!(search.len() <= 64 << 10, "search exceeds 64 KiB");
        let decoded;
        let pat = match q.s("search_mode") {
            "hex" => {
                decoded = unhex(search)
                    .ok()
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| anyhow!("expected hex byte pairs"))?;
                &decoded[..]
            }
            "" | "ascii" => search.as_bytes(),
            _ => bail!("unknown search mode"),
        };
        m["matches"] = json!(a
            .windows(pat.len())
            .enumerate()
            .filter_map(|(i, w)| (w == pat).then_some(offset + i))
            .collect::<Vec<_>>())
    }
    if q.b("diff")
        || ["other", "other_path", "other_data"]
            .iter()
            .any(|k| !q.s(k).is_empty())
    {
        let (b, n) = page(q.s("other_path"), q.s("other_data"), q.s("other"))?;
        m["differences"] = json!((0..a.len().max(b.len()))
            .filter_map(|i| (a.get(i) != b.get(i)).then_some(offset + i))
            .collect::<Vec<_>>());
        m["other_size"] = json!(n)
    }
    Ok(m)
}
const MAX_DEPTH: u8 = 16;
const MAX_FIELDS: usize = 1000;
fn varint(data: &mut &[u8]) -> Result<u64> {
    let mut n = 0;
    for i in 0..10 {
        let b = data
            .split_off_first()
            .ok_or_else(|| anyhow!("truncated protobuf varint"))?;
        ensure!(i < 9 || *b <= 1, "protobuf varint exceeds 64 bits");
        n |= ((b & 127) as u64) << (7 * i);
        if *b < 128 {
            return Ok(n);
        }
    }
    bail!("protobuf varint exceeds 64 bits")
}
fn float(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else if v.is_nan() {
        json!("NaN")
    } else if v < 0. {
        json!("-Inf")
    } else {
        json!("+Inf")
    }
}
fn fields(mut data: &[u8], depth: u8, count: &mut usize) -> Result<Vec<Value>> {
    let mut out = vec![];
    while !data.is_empty() {
        let tag = varint(&mut data)?;
        ensure!(
            (1..1 << 29).contains(&(tag >> 3)),
            "invalid protobuf field number"
        );
        *count += 1;
        ensure!(*count <= MAX_FIELDS, "protobuf exceeds {MAX_FIELDS} fields");
        let mut f = json!({"number":tag>>3,"wire":tag&7});
        match tag & 7 {
            0 => {
                let v = varint(&mut data)?;
                f["uint64"] = json!(v.to_string());
                f["int64"] = json!((v as i64).to_string());
                f["sint64"] = json!(((v >> 1) as i64 ^ -((v & 1) as i64)).to_string())
            }
            1 => {
                let v = u64::from_le_bytes(
                    data.split_off(..8)
                        .ok_or_else(|| anyhow!("truncated protobuf fixed64 (expected 8 bytes)"))?
                        .try_into()?,
                );
                f["uint64"] = json!(v.to_string());
                f["float64"] = float(f64::from_bits(v))
            }
            2 => {
                let n = usize::try_from(varint(&mut data)?)
                    .map_err(|_| anyhow!("protobuf length overflow"))?;
                let p = data
                    .split_off(..n)
                    .ok_or_else(|| anyhow!("truncated protobuf bytes (expected {n} bytes)"))?;
                f["length"] = json!(n);
                f["hex"] = json!(HEXLOWER.encode(&p[..n.min(64)]));
                if let Some(s) = std::str::from_utf8(p).ok().filter(|s| {
                    !s.chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                }) {
                    f["utf8"] = json!(&s[..s.floor_char_boundary(64)])
                }
                // Length-delimited bytes may be opaque. Bound even failed probes
                // and never recurse past the preview depth.
                if n > 0 && depth == MAX_DEPTH {
                    f["depth_limit"] = json!(MAX_DEPTH);
                } else if n > 0 {
                    match fields(p, depth + 1, count) {
                        Ok(v) => f["nested"] = Value::Array(v),
                        Err(e) if *count > MAX_FIELDS => return Err(e),
                        _ => (),
                    }
                }
            }
            5 => {
                let v = u32::from_le_bytes(
                    data.split_off(..4)
                        .ok_or_else(|| anyhow!("truncated protobuf fixed32 (expected 4 bytes)"))?
                        .try_into()?,
                );
                f["uint32"] = json!(v);
                f["float32"] = float(f32::from_bits(v) as f64)
            }
            _ => bail!("unsupported wire type (expected 0, 1, 2 or 5)"),
        }
        out.push(f)
    }
    Ok(out)
}
pub(super) fn protobuf(q: &Query) -> Result<Value> {
    let s = q.s("input").split_whitespace().collect::<String>();
    ensure!(
        s.len() <= (2 << 20) + 2,
        "encoded protobuf exceeds 1 MiB decoded"
    );
    let data = match q.s("encoding") {
        "" | "hex" => HEXLOWER_PERMISSIVE.decode(s.strip_prefix("0x").unwrap_or(&s).as_bytes()),
        "base64" => BASE64
            .decode(s.as_bytes())
            .or_else(|_| BASE64_NOPAD.decode(s.as_bytes())),
        _ => bail!("choose hex or base64"),
    }
    .ok()
    .filter(|v| !v.is_empty() && v.len() <= 1 << 20)
    .ok_or_else(|| anyhow!("expected encoded protobuf bytes up to 1 MiB"))?;
    Ok(json!({"bytes":data.len(),"fields":fields(&data,1,&mut 0)?}))
}
pub(super) fn hunt(b: &[u8]) -> Vec<String> {
    static FLAG: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(
            r"(?i)[a-z0-9_]{0,24}(?:flag|ctf|htb|thm|picoctf)\{[^{}\r\n]{1,200}\}",
        )
        .expect("valid static regex")
    });
    static ENCODED: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new("[A-Za-z0-9+/]{8,}={0,2}").expect("valid static regex")
    });
    let mut out = vec![];
    let mut add = |v: &[u8]| {
        for m in FLAG.find_iter(v).take(32) {
            let s = String::from_utf8_lossy(m.as_bytes()).into_owned();
            if out.len() < 64 && !out.contains(&s) {
                out.push(s)
            }
        }
    };
    add(b);
    let decoded = b
        .contains(&b'%')
        .then(|| codecs::unescape(b).unwrap_or_default());
    if let Some(d) = &decoded {
        add(d)
    }
    for m in ENCODED
        .find_iter(b)
        .chain(
            decoded
                .as_deref()
                .into_iter()
                .flat_map(|d| ENCODED.find_iter(d)),
        )
        .take(4096)
    {
        if m.len() > 65536 {
            continue;
        }
        let v = m.as_bytes();
        if let Ok(d) = BASE64_NOPAD.decode(v.split(|c| *c == b'=').next().unwrap_or_default()) {
            add(&d)
        }
        if let Ok(d) = HEXLOWER_PERMISSIVE.decode(v) {
            add(&d)
        }
    }
    out
}
fn magic(b: &[u8]) -> &'static str {
    const HEADERS: &[(&[u8], &str)] = &[
        (b"\x89PNG\r\n\x1a\n", "PNG"),
        (b"\xff\xd8\xff", "JPEG"),
        (b"PK\x03\x04", "ZIP"),
        (b"PK\x05\x06", "ZIP"),
        (b"\x1f\x8b", "GZIP"),
        (b"\x7fELF", "ELF"),
        (b"MZ", "PE"),
        (b"%PDF", "PDF"),
        (b"GIF8", "GIF"),
        (b"BM", "BMP"),
        (b"7z\xbc\xaf\x27\x1c", "7Z"),
        (b"Rar!", "RAR"),
        (b"BZh", "BZIP2"),
        (b"\xfd7zXZ", "XZ"),
        (b"\x28\xb5\x2f\xfd", "ZSTD"),
        (b"SQLite format 3\0", "SQLite"),
        (b"\xfe\xed\xfa\xce", "Mach-O"),
        (b"\xce\xfa\xed\xfe", "Mach-O"),
        (b"\xfe\xed\xfa\xcf", "Mach-O"),
        (b"\xcf\xfa\xed\xfe", "Mach-O"),
        (b"\xca\xfe\xba\xbe", "Mach-O"),
        (b"\xbe\xba\xfe\xca", "Mach-O"),
        (b"RIFF", "RIFF"),
        (b"OggS", "OGG"),
        (b"fLaC", "FLAC"),
        (b"\x00asm", "WASM"),
    ];
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return "WebP";
    }
    for &(p, k) in HEADERS {
        if b.starts_with(p) {
            return k;
        }
    }
    if b.get(257..262) == Some(b"ustar") {
        "TAR"
    } else {
        "unknown"
    }
}
fn tail(b: &[u8], k: &str) -> usize {
    let end = match k {
        "PNG" => b
            .windows(8)
            .position(|w| w == b"IEND\xaeB\x60\x82")
            .map(|i| i + 8),
        "JPEG" => b.windows(2).rposition(|w| w == [255, 217]).map(|i| i + 2),
        "ZIP" => b
            .windows(4)
            .rposition(|w| w == b"PK\x05\x06")
            .filter(|i| i + 22 <= b.len())
            .map(|i| i + 22 + le16(&b[i + 20..])),
        _ => None,
    };
    b.len().saturating_sub(end.unwrap_or(b.len()))
}
fn entropy(freq: &[usize; 256], size: usize) -> f64 {
    freq.iter()
        .filter(|&&n| n != 0)
        .map(|&n| {
            let p = n as f64 / size as f64;
            -p * p.log2()
        })
        .sum()
}
fn histogram(b: &[u8]) -> [usize; 256] {
    let mut freq = [0; 256];
    for &c in b {
        freq[c as usize] += 1
    }
    freq
}
fn high_entropy(b: &[u8]) -> Vec<Value> {
    let window = b.len().clamp(512, 1024);
    let mut ranges = Vec::<(usize, usize, f64)>::new();
    if b.len() < window {
        return vec![];
    }
    for start in (0..=b.len() - window)
        .step_by(window / 2)
        .chain(std::iter::once(b.len() - window))
    {
        let end = start + window;
        let bits = entropy(&histogram(&b[start..end]), window);
        if bits < 7.5 {
            continue;
        }
        if let Some(last) = ranges.last_mut().filter(|r| start <= r.1) {
            last.1 = end;
            last.2 = last.2.max(bits);
        } else if ranges.len() < 64 {
            ranges.push((start, end, bits))
        } else {
            break;
        }
    }
    ranges
        .into_iter()
        .map(|(start, end, peak)| json!({"offset":start,"length":end-start,"peak":peak}))
        .collect()
}
// Anchor on a BOM or two Latin characters at either byte alignment. Accept
// mixed scripts and surrogate pairs through a terminator, without appending
// arbitrary binary suffixes to unterminated ASCII runs.
fn wide_strings(b: &[u8]) -> Result<Vec<String>> {
    let anchor = regex::bytes::Regex::new(r"(?-u:\xff\xfe|(?:[\x20-\x7e\xa0-\xff]\x00){2,256})")?;
    let mut out = vec![];
    let mut consumed = 0;
    for m in anchor.find_iter(b) {
        if m.start() < consumed {
            continue;
        }
        let bom = m.as_bytes() == [255, 254];
        let start = if bom { m.end() } else { m.start() };
        let mut words = Vec::new();
        let mut terminated = false;
        for pair in b[start..].as_chunks::<2>().0.iter().take(256) {
            let n = u16::from_le_bytes([pair[0], pair[1]]);
            if n < 32 {
                terminated = n == 0;
                break;
            }
            words.push(n)
        }
        if !bom && !terminated {
            words.truncate(m.len() / 2)
        }
        if words.len() < 4 {
            continue;
        }
        if let Ok(text) = String::from_utf16(&words) {
            if !text.chars().any(char::is_control) {
                consumed = start + words.len() * 2;
                out.push(text);
                if out.len() == 200 {
                    break;
                }
            }
        }
    }
    Ok(out)
}
pub(super) fn inspect(q: &Query) -> Result<Value> {
    let b = q.read()?;
    let k = magic(&b);
    let block = b.len().div_ceil(1024).max(256);
    let mut overall = [0; 256];
    let mut ent = vec![];
    for v in b.chunks(block) {
        let freq = histogram(v);
        for (n, count) in overall.iter_mut().zip(freq) {
            *n += count
        }
        ent.push(entropy(&freq, v.len()));
    }
    let ascii = regex::bytes::Regex::new("[ -~]{4,512}")?
        .find_iter(&b)
        .take(200)
        .map(|m| String::from_utf8_lossy(m.as_bytes()).into_owned())
        .collect::<Vec<_>>();
    let wide = wide_strings(&b)?;
    let mut flags = hunt(&b);
    for flag in hunt(wide.join(" ").as_bytes()) {
        if !flags.contains(&flag) {
            flags.push(flag)
        }
    }
    Ok(
        json!({"entropy_overall":entropy(&overall,b.len()),"high_entropy":high_entropy(&b),"magic":k,"bytes":b.len(),"trailing":tail(&b,k),"entropy":(!ent.is_empty()).then_some(ent),"block":block,"ascii":(!ascii.is_empty()).then_some(ascii),"utf16le":wide,"flags":flags}),
    )
}
#[derive(Default)]
struct Audit {
    entries: Vec<Value>,
    flags: Vec<String>,
    seen: HashSet<String>,
    expanded: usize,
}
impl Audit {
    fn scan(&mut self, b: &[u8]) {
        if self.flags.len() < 256 {
            self.flags.extend(hunt(b))
        }
    }
    fn entry(
        &mut self,
        name: &str,
        link: bool,
        comment: &str,
        extra: &[u8],
        src: impl Read,
    ) -> Result<Vec<u8>> {
        ensure!(self.entries.len() < 10000, "archive entry limit exceeded");
        self.scan(format!("{name} {comment} {}", String::from_utf8_lossy(extra)).as_bytes());
        let p = name.replace('\\', "/");
        let mut warnings = vec![];
        if p.starts_with('/')
            || p.contains([':', '\0'])
            || p.split('/')
                .any(|c| c.trim_end_matches(' ') == ".." || rename::reserved(c))
        {
            warnings.push("unsafe path")
        }
        if link {
            warnings.push("link")
        }
        if !self
            .seen
            .insert(path_clean::clean(&p).to_string_lossy().to_lowercase())
        {
            warnings.push("shadowed duplicate")
        }
        let mut v = vec![];
        src.take(((16 << 20) + 1 - self.expanded) as u64)
            .read_to_end(&mut v)?;
        self.expanded += v.len();
        ensure!(self.expanded <= 16 << 20, "expanded archive exceeds 16 MiB");
        self.scan(&v);
        self.entries.push(json!({"name":name,"warnings":warnings,"comment":comment,"extra":HEXLOWER.encode(extra)}));
        Ok(v)
    }
}
fn le16(b: &[u8]) -> usize {
    u16::from_le_bytes(b[..2].try_into().expect("two-byte ZIP field")) as usize
}
fn le32(b: &[u8]) -> usize {
    u32::from_le_bytes(b[..4].try_into().expect("four-byte ZIP field")) as usize
}
// Walk the central records in order. ZipArchive's name index collapses
// repeated identical names, which are important evidence for this audit.
fn zip(a: &mut Audit, b: &[u8]) -> Result<String> {
    let err = "invalid zip archive";
    let at = b
        .windows(4)
        .rposition(|p| p == b"PK\x05\x06")
        .ok_or_else(|| anyhow!(err))?;
    let end = &b[at..];
    ensure!(
        end.len() >= 22 && end.len() == 22 + le16(&end[20..]),
        "{err}"
    );
    let mut pos = le32(&end[16..]);
    let central_start = pos;
    let mut remaining = central_start;
    let count = le16(&end[10..]);
    ensure!(count <= 10000, "archive entry limit exceeded");
    for _ in 0..count {
        let c = b
            .get(pos..at)
            .filter(|c| c.len() >= 46 && c.starts_with(b"PK\x01\x02"))
            .ok_or_else(|| anyhow!(err))?;
        let n = 46 + le16(&c[28..]);
        let x = n + le16(&c[30..]);
        let z = x + le16(&c[32..]);
        ensure!(z <= c.len() && c[8] & 1 == 0, "{err}");
        let local = b
            .get(le32(&c[42..])..central_start)
            .filter(|v| v.len() >= 30 && v.starts_with(b"PK\x03\x04"))
            .ok_or_else(|| anyhow!(err))?;
        let start = 30 + le16(&local[26..]) + le16(&local[28..]);
        ensure!(
            local.get(30..30 + le16(&local[26..])) == Some(&c[46..n])
                && local[6] & 1 == 0
                && le16(&local[8..]) == le16(&c[10..]),
            "ZIP local header mismatch"
        );
        let declared = le32(&c[24..]);
        ensure!(
            declared <= (16 << 20) - a.expanded,
            "expanded archive exceeds 16 MiB"
        );
        ensure!(
            declared <= archive_limit(le32(&c[20..])),
            "ZIP compression ratio exceeds limit"
        );
        let compressed = local
            .get(
                start
                    ..start
                        .checked_add(le32(&c[20..]))
                        .ok_or_else(|| anyhow!(err))?,
            )
            .ok_or_else(|| anyhow!(err))?;
        remaining = remaining
            .checked_sub(compressed.len())
            .ok_or_else(|| anyhow!("overlapping ZIP entries"))?;
        let src: Box<dyn Read + '_> = match le16(&c[10..]) {
            0 => Box::new(compressed),
            8 => Box::new(DeflateDecoder::new(compressed)),
            _ => bail!("unsupported compression algorithm"),
        };
        let bytes = a.entry(
            &String::from_utf8_lossy(&c[46..n]),
            le16(&c[40..]) & 0xf000 == 0xa000,
            &String::from_utf8_lossy(&c[x..z]),
            &c[n..x],
            src.take(declared as u64 + 1),
        )?;
        ensure!(
            bytes.len() == le32(&c[24..]) && crc32fast::hash(&bytes) as usize == le32(&c[16..]),
            "{err}"
        );
        pos += z
    }
    ensure!(pos == at, "{err}");
    Ok(String::from_utf8_lossy(&end[22..]).into_owned())
}
fn archive_limit(compressed: usize) -> usize {
    compressed.saturating_mul(200).clamp(64 << 10, 32 << 20)
}
pub(super) fn archive(q: &Query) -> Result<Value> {
    let b = q.read()?;
    let k = magic(&b);
    let mut a = Audit::default();
    let mut out = json!({});
    if k == "ZIP" {
        let trailing = tail(&b, k);
        a.scan(&b);
        out["format"] = json!("ZIP");
        out["trailing"] = json!(trailing);
        out["comment"] = json!(zip(&mut a, &b[..b.len() - trailing])?)
    } else {
        let reader: Box<dyn Read + '_> = match k {
            "GZIP" => Box::new(MultiGzDecoder::new(&b[..])),
            "BZIP2" => Box::new(bzip2_rs::DecoderReader::new(&b[..])),
            _ => Box::new(&b[..]),
        };
        let mut tar = tar::Archive::new(reader.take(archive_limit(b.len()) as u64));
        for file in tar.entries()? {
            let mut file = file?;
            let name = String::from_utf8_lossy(&file.path_bytes()).into_owned();
            let t = file.header().entry_type();
            a.entry(
                &name,
                t.is_symlink() || t.is_hard_link(),
                "",
                &[],
                &mut file,
            )?;
        }
        let mut rd = tar.into_inner();
        ensure!(
            !a.entries.is_empty() && rd.limit() > 0,
            "empty, oversized or unsupported archive"
        );
        let mut rest = vec![];
        rd.read_to_end(&mut rest)?;
        ensure!(rd.limit() > 0, "invalid archive trailer");
        let trailer = &rest[rest.iter().position(|c| *c != 0).unwrap_or(rest.len())..];
        a.scan(trailer);
        out["format"] = json!("TAR");
        out["trailing"] = json!(trailer.len())
    }
    let mut seen = HashSet::new();
    a.flags.retain(|f| seen.insert(f.clone()));
    out["entries"] = Value::Array(a.entries);
    out["flags"] = json!(a.flags);
    Ok(out)
}
#[test]
fn wire_limits() -> Result<()> {
    let parse = |s: &str| protobuf(&Query(json!({"input":s})));
    let m = parse("089601 11000000000000f03f 1a020803 250000803f 2a026869")?;
    let f = &m["fields"];
    assert_eq!(f[0]["sint64"], "75");
    assert_eq!(f[1]["float64"], 1.0);
    assert_eq!(f[2]["nested"][0]["sint64"], "-2");
    assert_eq!(f[3]["float32"], 1.0);
    assert_eq!(f[4]["utf8"], "hi");
    for s in [
        "00",
        "08ff",
        "0a05ab",
        "0b",
        "09",
        "0d",
        "xz",
        &"0801".repeat(1001),
        &"00".repeat((1 << 20) + 1),
    ] {
        assert!(parse(s).is_err())
    }
    let mut b = vec![8, 1];
    for _ in 0..20 {
        b = [vec![10, b.len() as u8], b].concat()
    }
    assert_eq!(
        parse(&HEXLOWER.encode(&b))?
            .to_string()
            .matches("nested")
            .count(),
        15
    );
    Ok(())
}
#[test]
fn page_and_strings() -> Result<()> {
    let v = hex(&Query(
        json!({"input":"zaaa\0","offset":1,"length":4,"other_data":"emFhYg==","search":"61 61","search_mode":"hex"}),
    ))?;
    assert_eq!(v["matches"], json!([1, 2]));
    assert_eq!(v["differences"], json!([3, 4]));
    assert!(v["output"]
        .as_str()
        .expect("expected string")
        .ends_with("aaa.\n"));
    let m = inspect(&Query(
        json!({"data":BASE64.encode(b"\xff\xd8\xffA\0B\0C\0D\0\xff\xd9tail")}),
    ))?;
    assert_eq!(m["magic"], "JPEG");
    assert_eq!(m["trailing"], 4);
    assert_eq!(m["utf16le"][0], "ABCD");
    assert_eq!(
        hunt(b"flag%7Bhi%7D 4854427b6865787d"),
        ["flag{hi}", "HTB{hex}"]
    );
    Ok(())
}
#[test]
fn tar_and_expansion() -> Result<()> {
    let mut t = tar::Builder::new(vec![]);
    let mut h = tar::Header::new_gnu();
    h.set_size(7);
    h.set_mode(0o600);
    h.set_cksum();
    t.append_data(&mut h, "file", &b"flag{x}"[..])?;
    let mut b = t.into_inner()?;
    b.extend(b"extra");
    let v = archive(&Query(json!({"data":BASE64.encode(&b)})))?;
    assert_eq!(v["format"], "TAR");
    assert_eq!(v["flags"][0], "flag{x}");
    assert_eq!(v["trailing"], 5);
    let mut a = Audit::default();
    a.entry("../x", true, "", &[], std::io::empty())?;
    a.entry("..\\X", false, "", &[], std::io::empty())?;
    assert_eq!(a.entries[0]["warnings"], json!(["unsafe path", "link"]));
    assert_eq!(a.entries[1]["warnings"][1], "shadowed duplicate");
    assert!(a.entry("x", false, "", &[], std::io::repeat(0)).is_err());
    Ok(())
}

#[test]
fn signatures_and_mixed_wide_text() -> Result<()> {
    for (b, kind) in [
        (b"\xcf\xfa\xed\xfe".as_slice(), "Mach-O"),
        (b"SQLite format 3\0", "SQLite"),
        (b"\x28\xb5\x2f\xfd", "ZSTD"),
        (b"\0asm", "WASM"),
    ] {
        assert_eq!(magic(b), kind);
    }
    let mut data = vec![0xa1];
    data.extend("flag{é🌲東京}\0".encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(wide_strings(&data)?, ["flag{é🌲東京}"]);
    assert_eq!(entropy(&[0; 256], 0), 0.);
    Ok(())
}
