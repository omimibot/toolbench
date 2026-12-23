use super::*;
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use std::io::Write;

fn ascii85(b: &[u8], decode: bool) -> Result<Vec<u8>> {
    let mut out = vec![];
    if !decode {
        for part in b.chunks(4) {
            let mut v = [0; 4];
            v[..part.len()].copy_from_slice(part);
            let mut n = u32::from_be_bytes(v);
            if n == 0 && part.len() == 4 {
                out.push(b'z');
                continue;
            }
            let mut digits = [0; 5];
            for c in digits.iter_mut().rev() {
                *c = (n % 85) as u8 + 33;
                n /= 85
            }
            out.extend_from_slice(&digits[..part.len() + 1])
        }
    } else {
        let (mut n, mut count) = (0u32, 0);
        for &c in b {
            if c <= 32 {
                continue;
            }
            if c == b'z' && count == 0 {
                out.extend([0; 4]);
                continue;
            }
            ensure!((33..=117).contains(&c), "invalid base85");
            n = n.wrapping_mul(85).wrapping_add((c - 33) as u32);
            count += 1;
            if count == 5 {
                out.extend(n.to_be_bytes());
                count = 0;
                n = 0
            }
        }
        if count > 0 {
            ensure!(count > 1, "invalid base85");
            for _ in count..5 {
                n = n.wrapping_mul(85).wrapping_add(84)
            }
            out.extend_from_slice(&n.to_be_bytes()[..count - 1])
        }
    }
    Ok(out)
}
fn braille(s: &str, decode: bool) -> Result<String> {
    let letters = "abcdefghijklmnopqrstuvwxyz,;:.!?'-";
    let cells = "⠁⠃⠉⠙⠑⠋⠛⠓⠊⠚⠅⠇⠍⠝⠕⠏⠟⠗⠎⠞⠥⠧⠺⠭⠽⠵⠂⠆⠒⠲⠖⠦⠄⠤"
        .chars()
        .collect::<Vec<_>>();
    let (mut number, mut capital) = (false, false);
    let mut out = String::new();
    for mut c in s.chars() {
        if " \n\t\r".contains(c) {
            out.push(c);
            number = false;
            continue;
        }
        if decode {
            match c {
                '⠠' => {
                    capital = true;
                    number = false;
                    continue;
                }
                '⠼' => {
                    number = true;
                    continue;
                }
                '⠰' => {
                    number = false;
                    continue;
                }
                _ => (),
            }
            let i = cells
                .iter()
                .position(|v| *v == c)
                .ok_or_else(|| anyhow!("unknown Braille cell"))?;
            c = if number && i < 10 {
                b"1234567890"[i] as char
            } else {
                number = false;
                letters.as_bytes()[i] as char
            };
            if capital && c.is_ascii_lowercase() {
                capital = false;
                c = c.to_ascii_uppercase()
            }
            out.push(c)
        } else {
            if c.is_ascii_digit() {
                if !number {
                    out.push('⠼')
                }
                number = true;
                out.push(cells[(c as usize - 48 + 9) % 10]);
                continue;
            }
            if number && ('a'..='j').contains(&c) {
                out.push('⠰')
            }
            number = false;
            if c.is_ascii_uppercase() {
                out.push('⠠');
                c = c.to_ascii_lowercase()
            }
            out.push(
                cells[letters
                    .find(c)
                    .ok_or_else(|| anyhow!("unsupported character {c:?}"))?],
            )
        }
    }
    Ok(out)
}
fn words(s: &str, nato: bool, decode: bool) -> Result<String> {
    let (alphabet, words) = if nato {
        ("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789","Alfa Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliett Kilo Lima Mike November Oscar Papa Quebec Romeo Sierra Tango Uniform Victor Whiskey X-ray Yankee Zulu Zero One Two Three Four Five Six Seven Eight Nine")
    } else {
        ("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,?'!/()&:;=+-_\"$@",".- -... -.-. -.. . ..-. --. .... .. .--- -.- .-.. -- -. --- .--. --.- .-. ... - ..- ...- .-- -..- -.-- --.. ----- .---- ..--- ...-- ....- ..... -.... --... ---.. ----. .-.-.- --..-- ..--.. .----. -.-.-- -..-. -.--. -.--.- .-... ---... -.-.-. -...- .-.-. -....- ..--.- .-..-. ...-..- .--.-.")
    };
    let codes = words.split_whitespace().collect::<Vec<_>>();
    let mut out = String::new();
    if decode {
        for word in s.to_uppercase().split_whitespace() {
            if word == "/" {
                out.push(' ');
                continue;
            }
            let word = match word {
                "ALPHA" if nato => "ALFA",
                "JULIET" if nato => "JULIETT",
                _ => word,
            };
            let i = codes
                .iter()
                .position(|c| c.eq_ignore_ascii_case(word))
                .ok_or_else(|| anyhow!("unknown code {word:?}"))?;
            out.push(alphabet.as_bytes()[i] as char)
        }
    } else {
        for c in s.to_uppercase().chars() {
            if !out.is_empty() {
                out.push(' ')
            }
            if " \t\r\n".contains(c) {
                out.push('/')
            } else {
                out.push_str(
                    codes[alphabet
                        .find(c)
                        .ok_or_else(|| anyhow!("unsupported character {c:?}"))?],
                )
            }
            ensure!(out.len() <= 4 << 20, "output too large")
        }
    }
    Ok(out)
}
fn convert(b: &[u8], algo: &str, d: bool, fmt: &str, key: &str) -> Result<Vec<u8>> {
    Ok(match algo {
        "base58" => {
            ensure!(
                b.len() <= if d { 16384 } else { 12000 },
                "Base58 limit is 12000 input bytes or 16384 encoded digits"
            );
            if d {
                bs58::decode(b).into_vec()?
            } else {
                bs58::encode(b).into_string().into_bytes()
            }
        }
        "base85" => ascii85(b, d)?,
        "braille" => braille(std::str::from_utf8(b)?, d)?.into_bytes(),
        "morse" | "nato" => words(std::str::from_utf8(b)?, algo == "nato", d)?.into_bytes(),
        "vigenere" => {
            ensure!(
                !key.is_empty() && key.bytes().all(|v| v.is_ascii_alphabetic()),
                "use an A–Z key"
            );
            let mut shifts = key.bytes().map(|c| c.to_ascii_uppercase() - 65).cycle();
            letters(b, |n| {
                let shift = shifts.next().expect("cycling a nonempty key");
                (n + if d { 26 - shift } else { shift }) % 26
            })
        }
        "gzip" => {
            ensure!(
                matches!(fmt, "" | "hex" | "base64"),
                "expected base64 or hex"
            );
            if d {
                let s = std::str::from_utf8(b)?.trim();
                let raw = if fmt == "hex" {
                    HEXLOWER_PERMISSIVE.decode(s.as_bytes())?
                } else {
                    unbase64(s)?
                };
                let mut out = vec![];
                MultiGzDecoder::new(&raw[..])
                    .take((4 << 20) + 1)
                    .read_to_end(&mut out)?;
                ensure!(out.len() <= 4 << 20, "gzip output exceeds 4 MiB");
                out
            } else {
                let mut z = GzEncoder::new(vec![], Compression::default());
                z.write_all(b)?;
                let buf = z.finish()?;
                if fmt == "hex" {
                    HEXLOWER.encode(&buf)
                } else {
                    BASE64.encode(&buf)
                }
                .into_bytes()
            }
        }
        _ => bail!("unknown algorithm"),
    })
}
fn letters(b: &[u8], mut f: impl FnMut(u8) -> u8) -> Vec<u8> {
    b.iter()
        .map(|&v| {
            if v.is_ascii_alphabetic() {
                let a = if v.is_ascii_uppercase() { 65 } else { 97 };
                a + f(v - a)
            } else {
                v
            }
        })
        .collect()
}
pub(super) fn classic(q: &Query) -> Result<Value> {
    ensure!(
        matches!(q.s("mode"), "" | "encode" | "decode"),
        "expected encode or decode"
    );
    let out = convert(
        q.s("input").as_bytes(),
        q.s("algorithm"),
        q.s("mode") == "decode",
        q.s("format"),
        q.s("key"),
    )?;
    Ok(if let Ok(s) = std::str::from_utf8(&out) {
        json!({"output":s})
    } else {
        json!({"output":HEXLOWER.encode(&out),"warnings":["Binary output shown as hex"]})
    })
}
pub(super) fn unescape(b: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(b.len());
    let mut it = b.iter();
    while let Some(&c) = it.next() {
        match c {
            b'+' => out.push(32),
            b'%' => {
                let mut n = 0;
                for _ in 0..2 {
                    n = n * 16
                        + it.next()
                            .and_then(|v| (*v as char).to_digit(16))
                            .ok_or_else(|| anyhow!("invalid URL escape"))?
                }
                out.push(n as u8)
            }
            _ => out.push(c),
        }
    }
    Ok(out)
}
pub(super) fn url_encode(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(b.len());
    for &c in b {
        if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
            out.push(c as char)
        } else if c == 32 {
            out.push('+')
        } else {
            write!(out, "%{c:02X}").expect("writing to memory cannot fail")
        }
    }
    out
}
fn transform(b: &[u8], step: &str) -> Result<Vec<u8>> {
    let (op, arg) = step.split_once(':').unwrap_or((step, ""));
    let s = || std::str::from_utf8(b);
    Ok(match op {
        "b58e" | "b58d" | "b85e" | "b85d" | "morse_e" | "morse_d" | "gzip_e" | "gzip_d"
        | "nato_e" | "nato_d" => convert(
            b,
            match op[..op.len() - 1].trim_end_matches('_') {
                "b58" => "base58",
                "b85" => "base85",
                a => a,
            },
            op.ends_with('d'),
            arg,
            "",
        )?,
        "b64e" => BASE64.encode(b).into_bytes(),
        "b64d" => BASE64_NOPAD.decode(
            s()?.trim()
                .trim_end_matches('=')
                .replace(['\r', '\n'], "")
                .as_bytes(),
        )?,
        "b32e" => data_encoding::BASE32.encode(b).into_bytes(),
        "b32d" => data_encoding::BASE32_NOPAD.decode(
            s()?.trim()
                .trim_end_matches('=')
                .to_ascii_uppercase()
                .as_bytes(),
        )?,
        "to_hex" => HEXLOWER.encode(b).into_bytes(),
        "from_hex" => unhex(s()?)?,
        "urle" => url_encode(b).into_bytes(),
        "urld" => unescape(b)?,
        "rev" => String::from_utf8_lossy(b)
            .chars()
            .rev()
            .collect::<String>()
            .into_bytes(),
        "rot" | "rot13" => {
            let n = if op == "rot" {
                arg.parse::<i64>()?.rem_euclid(26) as u8
            } else {
                13
            };
            letters(b, |x| (x + n) % 26)
        }
        "atbash" => letters(b, |x| 25 - x),
        "xor" => {
            let key = if let Some(k) = arg.strip_prefix("0x") {
                HEXLOWER_PERMISSIVE.decode(k.as_bytes())?
            } else {
                arg.as_bytes().to_vec()
            };
            ensure!(!key.is_empty(), "invalid operation {op:?}");
            b.iter()
                .zip(key.iter().cycle())
                .map(|(c, k)| c ^ k)
                .collect()
        }
        _ => match op.to_ascii_lowercase().replace('-', "").as_str() {
            "md5" => HEXLOWER.encode(&md5::Md5::digest(b)),
            "sha1" => HEXLOWER.encode(&sha1::Sha1::digest(b)),
            "sha256" => HEXLOWER.encode(&Sha256::digest(b)),
            "sha512" => HEXLOWER.encode(&sha2::Sha512::digest(b)),
            "crc32" => format!("{:08x}", crc32fast::hash(b)),
            _ => bail!("invalid operation {op:?}"),
        }
        .into_bytes(),
    })
}
pub(super) fn chain(q: &Query) -> Result<Value> {
    let mut b = q.s("input").as_bytes().to_vec();
    if let Some(steps) = q.0["steps"].as_array() {
        ensure!(steps.len() <= 64, "too many operations");
        for step in steps {
            b = transform(&b, step.as_str().unwrap_or_default())?;
            ensure!(b.len() <= 4 << 20, "output too large")
        }
    }
    Ok(json!({"output":String::from_utf8_lossy(&b)}))
}
pub(super) fn decode(q: &Query) -> Result<Value> {
    let b = q.s("input").as_bytes();
    ensure!(b.len() <= 65536, "decode limit is 64 KiB");
    ensure!(
        !matches!(q.s("mode"), "hex" | "brute" | "crib"),
        "XOR recovery is unsupported"
    );
    let mut out = json!({});
    for op in ["from_hex", "b64d", "b32d", "urld", "rot13", "atbash", "rev"] {
        if let Ok(v) = transform(b, op) {
            let score = v
                .iter()
                .map(|&c| {
                    if b" etaoinshrdluETAOIN".contains(&c) {
                        3
                    } else if c.is_ascii_alphabetic() {
                        2
                    } else if (32..127).contains(&c) || c == 10 {
                        1
                    } else {
                        -5
                    }
                })
                .sum::<i32>();
            if v != b && score > 0 {
                out[op] = json!(String::from_utf8_lossy(&v))
            }
        }
    }
    Ok(json!({"candidates":out}))
}
#[test]
fn known_encodings() -> Result<()> {
    for (a, s, want) in [
        ("base58", "Hello World", "JxF12TrwUP45BMd"),
        ("base58", "\0\0a", "112g"),
        ("base85", "Hello", "87cURDZ"),
        ("morse", "SOS 1", "... --- ... / .----"),
        ("nato", "ABC", "Alfa Bravo Charlie"),
        ("braille", "Abc 12a", "⠠⠁⠃⠉ ⠼⠁⠃⠰⠁"),
        ("vigenere", "Attack at dawn!", "Lxfopv ef rnhr!"),
        ("gzip", "abc", ""),
    ] {
        let b = convert(s.as_bytes(), a, false, "hex", "LEMON")?;
        if !want.is_empty() {
            assert_eq!(b, want.as_bytes())
        }
        assert_eq!(convert(&b, a, true, "hex", "LEMON")?, s.as_bytes())
    }
    let encoded = convert(&vec![1; (4 << 20) + 1], "gzip", false, "", "")?;
    assert!(convert(&encoded, "gzip", true, "", "").is_err());
    Ok(())
}
#[test]
fn chain_roundtrip() -> Result<()> {
    for steps in [
        "b64e b64d",
        "b32e b32d",
        "urle urld",
        "to_hex from_hex",
        "rev rev",
        "atbash atbash",
        "rot:3 rot:-3",
        "xor:0x41 xor:A",
    ] {
        let s = "Abz /+🌲";
        let q = Query(json!({"input":s,"steps":steps.split_whitespace().collect::<Vec<_>>()}));
        assert_eq!(chain(&q)?["output"], s)
    }
    assert_eq!(
        chain(&Query(
            json!({"input":"SOS","steps":["morse_e","gzip_e","b85e","b58e","b58d","b85d","gzip_d","morse_d"]})
        ))?["output"],
        "SOS"
    );
    assert!(chain(&Query(json!({"steps":vec!["rev";65]}))).is_err());
    Ok(())
}
