const WORDS:&str="acorn amber apple apron arch arrow atlas autumn bamboo basket bay beach bear bell birch bloom blue boat bolt bread brook cabin cactus camel candle cedar cherry cloud clover coast coral crane dawn deer delta dune eagle earth echo elm ember fern field finch flame flower forest fox frost garden glass gold grape green grove harbor hazel hill honey horse island jade jasmine kite lake lantern leaf lemon lily lion lotus maple meadow mint moon moss mountain night north oak ocean olive orange owl pearl pebble pine plum pond quartz rain raven reef river robin rose ruby sail sand seed shell silver sky snow solar sparrow spring star stone storm sun swift tiger trail tree valley violet water wave willow wind wing wolf wood yellow zebra";
const LOREM: [&str; 5] = [
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit.",
    "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.",
    "Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris.",
    "Duis aute irure dolor in reprehenderit in voluptate velit esse.",
    "Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt.",
];

use super::*;
use jiff::Timestamp;
use rand::{rngs::OsRng, seq::SliceRandom, Rng};
fn id(mode: &str) -> String {
    let mut b: [u8; 16] = OsRng.gen();
    if mode == "uuidv4" {
        b[6] = b[6] & 15 | 64
    } else {
        let mut ms = Timestamp::now().as_millisecond();
        if mode == "uuidv7" {
            static SEQUENCE: Mutex<i64> = Mutex::new(0);
            let mut seq = SEQUENCE.lock().unwrap_or_else(|e| e.into_inner());
            *seq = (ms << 12).max(*seq + 1);
            ms = *seq >> 12;
            b[6..8].copy_from_slice(&(0x7000 | (*seq as u16 & 4095)).to_be_bytes());
        }
        b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
        if mode == "ulid" {
            let n = u128::from_be_bytes(b);
            return (0..26)
                .rev()
                .map(|i| {
                    b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"[((n >> (5 * i)) & 31) as usize] as char
                })
                .collect();
        }
    }
    b[8] = b[8] & 63 | 128;
    let s = HEXLOWER.encode(&b);
    format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
}

pub(super) fn secrets(q: &Query) -> Result<Value> {
    let (count, n, mode) = (q.n("count"), q.n("length"), q.s("mode"));
    ensure!(
        (0..=500).contains(&count) && (0..=256).contains(&n),
        "count 1–500, length 1–256"
    );
    let n = if n > 0 {
        n
    } else if mode == "passphrase" {
        10
    } else {
        21
    };
    let chars = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_!@#$%^&*+=";
    let words = WORDS.split_whitespace().collect::<Vec<_>>();
    let alphabet = if mode == "password" {
        &chars[..]
    } else {
        &chars[..64]
    };
    let bits = match mode {
        "uuidv4" => 122.,
        "uuidv7" => 62.,
        "ulid" => 80.,
        "passphrase" => n as f64 * (words.len() as f64).log2(),
        "password" | "nanoid" => n as f64 * (alphabet.len() as f64).log2(),
        _ => bail!("unknown generator"),
    };
    let mut rng = rand::thread_rng();
    let values: Vec<_> = (0..count.max(1))
        .map(|_| match mode {
            "password" | "nanoid" => (0..n)
                .map(|_| {
                    *alphabet
                        .choose(&mut rng)
                        .expect("nonempty password alphabet") as char
                })
                .collect(),
            "passphrase" => (0..n)
                .map(|_| *words.choose(&mut rng).expect("nonempty word list"))
                .collect::<Vec<_>>()
                .join("-"),
            _ => id(mode),
        })
        .collect();
    Ok(json!({"entropy_bits":bits,"values":values}))
}

pub(super) fn mock(q: &Query) -> Result<Value> {
    let n = q.n("count") as usize;
    let output = match q.s("mode") {
        "slug" => q
            .s("input")
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-"),
        "lorem" => {
            ensure!((1..=20).contains(&n), "choose 1–20 paragraphs");
            (0..n)
                .map(|i| {
                    (0..4)
                        .map(|j| LOREM[(i + j) % 5])
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        }
        "dataset" => {
            ensure!(
                (1..=200).contains(&n) && matches!(q.s("format"), "" | "json" | "csv"),
                "choose JSON or CSV and 1–200 rows"
            );
            let mut rng = rand::thread_rng();
            let mut rows = vec![];
            for i in 1..=n {
                let first = ["Ana", "Sam", "Kai", "Mira", "Alex", "Jo"]
                    .choose(&mut rng)
                    .expect("nonempty first names");
                let last = ["Chen", "Rao", "Lee", "Miller", "Silva"]
                    .choose(&mut rng)
                    .expect("nonempty last names");
                let t = Timestamp::from_second(
                    Timestamp::now().as_second() - rng.gen_range(0..365) * 86400,
                )?;
                let cents = rng.gen_range(0..100000);
                let amount = if cents % 100 == 0 {
                    json!(cents / 100)
                } else {
                    json!(cents as f64 / 100.)
                };
                rows.push(json!({
                    "id": i,
                    "uuid": id("uuidv4"),
                    "name": format!("{first} {last}"),
                    "email": format!("user{i}@example.com"),
                    "role": (["viewer","editor","admin"].choose(&mut rng)),
                    "active": rng.gen::<bool>(),
                    "created_at": t.to_string(),
                    "amount": amount
                }))
            }
            if q.s("format") == "csv" {
                let keys = "id,uuid,name,email,role,active,amount,created_at";
                let mut out = format!("{keys}\n");
                for row in rows {
                    out += &keys
                        .split(',')
                        .map(|k| row[k].to_string().trim_matches('"').to_owned())
                        .collect::<Vec<_>>()
                        .join(",");
                    out.push('\n')
                }
                out
            } else {
                serde_json::to_string_pretty(&rows)?
            }
        }
        _ => bail!("unknown generator"),
    };
    Ok(json!({"output":output}))
}

#[test]
fn monotonic() {
    let mut prev = id("uuidv7");
    for _ in 0..500 {
        let next = id("uuidv7");
        assert!(next > prev);
        prev = next
    }
    assert_eq!(id("ulid").len(), 26)
}

#[test]
fn generator_formats() {
    for (mode, pattern) in [
        ("password", ".{21}"),
        ("passphrase", "([a-z]+-){9}[a-z]+"),
        ("ulid", "[0-7][0-9A-HJKMNP-TV-Z]{25}"),
        ("nanoid", "[a-zA-Z0-9_-]{21}"),
        ("uuidv4", "[a-f0-9-]{14}4...-[89ab][a-f0-9-]{16}"),
        ("uuidv7", "[a-f0-9-]{14}7...-[89ab][a-f0-9-]{16}"),
    ] {
        let re = Regex::new(&format!("^{pattern}$")).expect("generator formats fixture");
        let v =
            secrets(&Query(json!({"mode":mode,"count":100}))).expect("generator formats fixture");
        assert!(v["entropy_bits"].as_f64().expect("expected number") >= 60.);
        assert!(v["values"]
            .as_array()
            .expect("expected array")
            .iter()
            .all(|s| re.is_match(s.as_str().expect("expected string"))));
    }
    let v = mock(&Query(json!({"mode":"dataset","format":"csv","count":3})))
        .expect("generator formats fixture");
    assert_eq!(
        v["output"]
            .as_str()
            .expect("expected string")
            .lines()
            .count(),
        4
    );
}
