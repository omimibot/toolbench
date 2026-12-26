use super::*;
use std::f64::consts::{E, PI};
type Factors = &'static [(&'static str, f64)];
const UNITS: &[(&str, Factors)] = &[
    (
        "length",
        &[
            ("cm", 0.01),
            ("ft", 0.3048),
            ("in", 0.0254),
            ("km", 1000.0),
            ("m", 1.0),
            ("mi", 1609.344),
            ("mm", 0.001),
            ("nmi", 1852.0),
            ("yd", 0.9144),
        ],
    ),
    (
        "mass",
        &[
            ("g", 0.001),
            ("kg", 1.0),
            ("lb", 0.45359237),
            ("mg", 1e-06),
            ("oz", 0.028349523125),
            ("st", 6.35029318),
            ("t", 1000.0),
        ],
    ),
    (
        "temperature",
        &[("C", 1.0), ("F", 0.5555555555555556), ("K", 1.0)],
    ),
    (
        "area",
        &[
            ("acre", 4046.8564224),
            ("cm²", 0.0001),
            ("ft²", 0.09290304),
            ("ha", 10000.0),
            ("in²", 0.00064516),
            ("km²", 1000000.0),
            ("mi²", 2589988.110336),
            ("mm²", 1e-06),
            ("m²", 1.0),
        ],
    ),
    (
        "volume",
        &[
            ("L", 1.0),
            ("cm³", 0.001),
            ("fl oz (US)", 0.0295735295625),
            ("ft³", 28.316846592),
            ("gal (US)", 3.785411784),
            ("mL", 0.001),
            ("m³", 1000.0),
            ("qt (US)", 0.946352946),
        ],
    ),
    (
        "speed",
        &[
            ("ft/s", 0.3048),
            ("km/h", 0.2777777777777778),
            ("kn", 0.5144444444444445),
            ("m/s", 1.0),
            ("mph", 0.44704),
        ],
    ),
    (
        "time",
        &[
            ("day", 86400.0),
            ("h", 3600.0),
            ("min", 60.0),
            ("ms", 0.001),
            ("s", 1.0),
            ("week", 604800.0),
        ],
    ),
    (
        "angle",
        &[
            ("deg", PI / 180.0),
            ("grad", PI / 200.0),
            ("rad", 1.0),
            ("turn", 2.0 * PI),
        ],
    ),
    (
        "pressure",
        &[
            ("MPa", 1000000.0),
            ("Pa", 1.0),
            ("atm", 101325.0),
            ("bar", 100000.0),
            ("kPa", 1000.0),
            ("psi", 6894.757293168),
            ("torr", 133.32236842105263),
        ],
    ),
    (
        "energy",
        &[
            ("BTU", 1055.05585262),
            ("J", 1.0),
            ("Wh", 3600.0),
            ("cal", 4.184),
            ("eV", 1.602176634e-19),
            ("kJ", 1000.0),
            ("kWh", 3600000.0),
            ("kcal", 4184.0),
        ],
    ),
];

pub(crate) fn catalog() -> Value {
    UNITS
        .iter()
        .map(|(k, v)| {
            (
                (*k).to_owned(),
                json!(v.iter().map(|u| u.0).collect::<Vec<_>>()),
            )
        })
        .collect()
}

fn number(q: &Query, k: &str) -> f64 {
    q.0[k].as_f64().unwrap_or_default()
}

pub(super) fn units(q: &Query) -> Result<Value> {
    let (from, to) = (q.s("from"), q.s("to"));
    let bad = "select valid units";
    let units = UNITS
        .iter()
        .find(|u| u.0 == q.s("category"))
        .ok_or_else(|| anyhow!(bad))?
        .1;
    let factor = units
        .iter()
        .find(|u| u.0 == from)
        .ok_or_else(|| anyhow!(bad))?
        .1;
    ensure!(units.iter().any(|u| u.0 == to), bad);
    let offset = |u: &str| match u {
        "F" => 32.,
        "K" => 273.15,
        _ => 0.,
    };
    let mut values = json!({});
    let x = number(q, "value");
    for &(u, f) in units {
        let v = if u == from {
            x
        } else {
            (x - offset(from)) * factor / f + offset(u)
        };
        ensure!(v.is_finite(), "conversion overflow");
        values[u] = json!(v);
    }
    Ok(json!({"result":values[to],"values":values}))
}

pub(super) fn math(q: &Query) -> Result<Value> {
    let (x, y) = (number(q, "x"), number(q, "y"));
    let check = |v: f64| -> Result<f64> {
        ensure!(v.is_finite(), "undefined or out of range");
        Ok(v)
    };
    Ok(match q.s("mode") {
        "expr" => {
            let mut p = Expression(q.s("input"));
            ensure!(p.0.len() <= 4096, "expression exceeds 4096 bytes");
            let v = p.parse(0, 0)?;
            ensure!(
                p.peek().is_none(),
                "unexpected input at byte {}",
                q.s("input").len() - p.0.len()
            );
            json!({"result":v})
        }
        "percent" => {
            json!({
                "percent_of": check(x*y/100.)?,
                "change_percent": (x!=0.).then(||check((y-x)/x*100.)).transpose()?,
                "ratio_percent": (y!=0.).then(||check(x/y*100.)).transpose()?
            })
        }
        "loan" => {
            let (p, r, n) = (
                number(q, "principal"),
                number(q, "annual_rate") / 1200.,
                q.n("months") as f64,
            );
            ensure!(
                p > 0. && r >= 0. && (1.0..=1200.).contains(&n),
                "use positive principal, nonnegative rate and 1–1200 months"
            );
            let (payment, total) = if r > 0. {
                let m = p * (r / -(-n * r.ln_1p()).exp_m1());
                (m, check(m * n)?)
            } else {
                (p / n, p)
            };
            json!({"monthly_payment":payment,"total_payment":total,"total_interest":total-p})
        }
        _ => bail!("invalid calculation mode"),
    })
}

struct Expression<'a>(&'a str);
impl Expression<'_> {
    fn peek(&mut self) -> Option<u8> {
        self.0 = self.0.trim_start_matches([' ', '\t', '\n', '\r']);
        self.0.bytes().next()
    }
    fn take(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }
    // Powers associate right, binding more tightly than unary signs.
    fn parse(&mut self, min: u8, d: u8) -> Result<f64> {
        ensure!(d < 64, "expression nesting exceeds 64 levels");
        let mut v = self.atom(d + 1)?;
        while v.is_finite() {
            let op = self.peek().unwrap_or_default();
            let prec = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' | b'%' => 2,
                b'^' => 4,
                _ => return Ok(v),
            };
            if prec < min {
                return Ok(v);
            }
            self.0 = &self.0[1..];
            let b = self.parse(prec + u8::from(op != b'^'), d + 1)?;
            ensure!(
                !matches!(op, b'/' | b'%') || b != 0.,
                "division or remainder by zero"
            );
            v = match op {
                b'+' => v + b,
                b'-' => v - b,
                b'*' => v * b,
                b'/' => v / b,
                b'%' => v % b,
                _ => v.powf(b),
            };
        }
        bail!("calculation overflow or invalid function domain")
    }
    fn atom(&mut self, d: u8) -> Result<f64> {
        if self.take(b'-') {
            return Ok(-self.parse(3, d)?);
        }
        if self.take(b'+') {
            return self.parse(3, d);
        }
        if self.take(b'(') {
            let v = self.parse(0, d)?;
            ensure!(self.take(b')'), "expected closing parenthesis");
            return Ok(v);
        }
        if self.peek().is_some_and(|c| c.is_ascii_lowercase()) {
            let i = self.0.bytes().take_while(u8::is_ascii_alphanumeric).count();
            let name = &self.0[..i];
            self.0 = &self.0[i..];
            match name {
                "pi" => return Ok(PI),
                "e" => return Ok(E),
                _ => (),
            }
            ensure!(self.take(b'('), "expected function call or constant");
            let mut v = self.parse(0, d)?;
            v = match name {
                "sqrt" => v.sqrt(),
                "ln" => v.ln(),
                "log10" => v.log10(),
                "sin" => v.sin(),
                "cos" => v.cos(),
                "tan" => v.tan(),
                "abs" => v.abs(),
                "floor" => v.floor(),
                "ceil" => v.ceil(),
                "round" => v.round(),
                "min" | "max" => {
                    while self.take(b',') {
                        let b = self.parse(0, d)?;
                        v = if name == "min" { v.min(b) } else { v.max(b) }
                    }
                    v
                }
                _ => bail!("unknown function {name}"),
            };
            ensure!(self.take(b')'), "expected closing parenthesis");
            return Ok(v);
        }
        let mut i = self
            .0
            .bytes()
            .take_while(|c| c.is_ascii_digit() || *c == b'.')
            .count();
        if self.0[i..].starts_with(['e', 'E']) {
            i += 1;
            if self.0[i..].starts_with(['+', '-']) {
                i += 1
            }
            i += self.0[i..].bytes().take_while(u8::is_ascii_digit).count()
        }
        let v = self.0[..i]
            .parse()
            .map_err(|_| anyhow!("expected a valid number"));
        self.0 = &self.0[i..];
        v
    }
}

fn float_fields(v: u64, e: usize, f: usize) -> Value {
    let mask = (1i64 << e) - 1;
    let b = (v >> f) as i64 & mask;
    let mant = v & ((1 << f) - 1);
    let width = (1 + e + f) / 4;
    json!({
        "sign": v>>(e+f),
        "biased_exponent": b,
        "unbiased_exponent": (b!=mask).then_some(b.max(1)-(mask>>1)),
        "mantissa": format!("{mant:0f$b}"),
        "hex": format!("0x{v:0width$X}"),
        "nan": b==mask&&mant!=0,
        "inf": b==mask&&mant==0,
        "subnormal": b==0&&mant!=0
    })
}

fn parse_float(s: &str) -> Result<(f64, f32)> {
    let bad = || {
        anyhow!(
            "strconv.ParseFloat: parsing {}: invalid syntax",
            ascii::go_quote(s)
        )
    };
    let mut clean = std::borrow::Cow::Borrowed(s);
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    let hex = unsigned.starts_with("0x") || unsigned.starts_with("0X");
    if s.contains('_') {
        let bytes = s.as_bytes();
        for (i, _) in s.match_indices('_') {
            let digit = |c: &u8| {
                if hex {
                    c.is_ascii_hexdigit()
                } else {
                    c.is_ascii_digit()
                }
            };
            ensure!(
                i > 0
                    && (digit(&bytes[i - 1]) || hex && matches!(bytes[i - 1], b'x' | b'X'))
                    && bytes.get(i + 1).is_some_and(digit),
                bad()
            )
        }
        clean = std::borrow::Cow::Owned(s.replace('_', ""));
    }
    let (wide, narrow) = if hex {
        let (mant, exp) = clean.trim_start_matches(['-', '+'])[2..]
            .split_once(['p', 'P'])
            .ok_or_else(bad)?;
        let exp = exp.parse::<i32>().map_err(|_| bad())?;
        let (whole, frac) = mant.split_once('.').unwrap_or((mant, ""));
        ensure!(!whole.is_empty() || !frac.is_empty(), bad());
        let mut n = 0.;
        let mut scale = exp.saturating_sub(4 * frac.len() as i32);
        for c in whole.chars().chain(frac.chars()) {
            let digit = c.to_digit(16).ok_or_else(bad)?;
            if n < 1e18 {
                n = n * 16. + digit as f64
            } else {
                scale = scale.saturating_add(4)
            }
        }
        if s.starts_with('-') {
            n = -n
        }
        if n != 0. {
            n *= 2f64.powi(scale.max(-1022));
            if scale < -1022 {
                n *= 2f64.powi(scale + 1022)
            }
        }
        (n, n as f32)
    } else {
        let n = clean.parse::<f64>().map_err(|_| bad())?;
        ensure!(!n.is_nan() || s.eq_ignore_ascii_case("nan"), bad());
        (n, clean.parse::<f32>().map_err(|_| bad())?)
    };
    ensure!(
        !wide.is_infinite() || matches!(unsigned.to_ascii_lowercase().as_str(), "inf" | "infinity"),
        "strconv.ParseFloat: parsing {}: value out of range",
        ascii::go_quote(s)
    );
    Ok((wide, narrow))
}

fn integer(s: &str) -> Result<u64> {
    let s = s.trim();
    let neg = s.starts_with('-');
    let s = s.strip_prefix('-').unwrap_or(s);
    let (base, v) = match s
        .get(..2)
        .filter(|_| s.len() > 2)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("0x") => (16, &s[2..]),
        Some("0o") => (8, &s[2..]),
        Some("0b") => (2, &s[2..]),
        _ => (10, s),
    };
    let error = |msg: &str| anyhow!("strconv.ParseUint: parsing {}: {msg}", ascii::go_quote(v));
    ensure!(!v.starts_with('+'), error("invalid syntax"));
    let n = u64::from_str_radix(v, base).map_err(|e| match e.kind() {
        std::num::IntErrorKind::PosOverflow if neg => anyhow!("signed integer overflow"),
        std::num::IntErrorKind::PosOverflow => error("value out of range"),
        _ => error("invalid syntax"),
    })?;
    if neg {
        ensure!(n <= 1 << 63, "signed integer overflow");
        Ok(n.wrapping_neg())
    } else {
        Ok(n)
    }
}

fn bytes(q: &Query) -> Result<Value> {
    let re = Regex::new(r"(?i)^([0-9]+(?:\.[0-9]+)?)\s*([kmgtpe]?)(i?)(b|bps|b/s)?$")?;
    let amount = |s: &str, speed: bool| -> Result<f64> {
        let bad = "expected size in bytes or speed in Mbps";
        let m = re.captures(s.trim()).ok_or_else(|| anyhow!(bad))?;
        let suffix = m.get(4).map_or("", |x| x.as_str());
        ensure!(
            (speed || suffix.len() <= 1) && (m[3].is_empty() || !m[2].is_empty()),
            bad
        );
        let mut v = m[1].parse::<f64>()?;
        if !m[2].is_empty() {
            let base: f64 = if m[3].is_empty() { 1000. } else { 1024. };
            v *= base.powi(
                " KMGTPE"
                    .find(&m[2].to_uppercase())
                    .ok_or_else(|| anyhow!(bad))? as i32,
            )
        } else if speed && suffix.is_empty() {
            v *= 1e6
        }
        ensure!(v <= 1e24 && (!speed || v >= 1.), "quantity out of range");
        Ok(v)
    };
    let n = amount(q.s("input"), false)?;
    let mut out = json!({"bytes":n,"si":{},"iec":{}});
    for (i, c) in "KMGTPE".chars().enumerate() {
        out["si"][format!("{c}B")] = json!(n / 1000f64.powi(i as i32 + 1));
        out["iec"][format!("{c}iB")] = json!(n / 1024f64.powi(i as i32 + 1))
    }
    let mut times = vec![];
    for s in ["10 Mbps", "100 Mbps", "1 Gbps", "10 Gbps", q.s("speed")] {
        if !s.is_empty() {
            let b = amount(s, true)?;
            times.push(json!({"bps":b,"seconds":8.*n/b}))
        }
    }
    out["transfer"] = Value::Array(times);
    Ok(out)
}

pub(super) fn calc(q: &Query) -> Result<Value> {
    let s = q.s("input").trim();
    match q.s("mode") {
        "bytes" => bytes(q),
        "float" => {
            let (wide, narrow) = parse_float(s)?;
            let bits = if wide.is_nan() {
                0x7ff8000000000001
            } else {
                wide.to_bits()
            };
            Ok(json!({
                "float32":float_fields(narrow.to_bits().into(),8,23),
                "float64":float_fields(bits,11,52)
            }))
        }
        "bitwise" => {
            let mut n = integer(s)?;
            if !q.s("op").is_empty() {
                let b = integer(q.s("other"))?;
                n = match q.s("op") {
                    "and" => n & b,
                    "or" => n | b,
                    "xor" => n ^ b,
                    "shl" => n.checked_shl(b.min(64) as u32).unwrap_or(0),
                    "shr" => n.checked_shr(b.min(64) as u32).unwrap_or(0),
                    _ => bail!("invalid operation"),
                }
            }
            Ok(json!({
                "unsigned": n.to_string(),
                "signed": (n as i64).to_string(),
                "binary": n.to_be_bytes().map(|b|format!("{b:08b}")).join(" "),
                "hex": format!("0x{n:016X}"),
                "octal": format!("0o{n:o}"),
                "big_endian": HEXLOWER.encode(&n.to_be_bytes()),
                "little_endian": HEXLOWER.encode(&n.to_le_bytes()),
                "popcount": n.count_ones()
            }))
        }
        _ => bail!("invalid mode"),
    }
}

#[test]
fn expressions() -> Result<()> {
    for (s, v) in [
        ("-2^2 + 2^3^2", 508.),
        ("2^-3", 0.125),
        ("max(1,abs(-2),min(4,3))", 3.),
        ("ln(e)+log10(100)+sqrt(9)", 6.),
    ] {
        assert_eq!(Expression(s).parse(0, 0)?, v)
    }
    for s in ["1/0", "sqrt(-1)", "(2", "1%0", &"-".repeat(70)] {
        assert!(Expression(s).parse(0, 0).is_err())
    }
    assert_eq!(integer("-1").expect("expressions fixture"), u64::MAX);
    assert_eq!(catalog().as_object().expect("expected object").len(), 10);
    Ok(())
}

#[test]
fn unit_categories() {
    for (category, from, to, x, result) in [
        ("temperature", "C", "F", 0., 32.),
        ("length", "in", "cm", 1., 2.54),
        ("mass", "kg", "g", 1., 1000.),
        ("speed", "m/s", "km/h", 1., 3.6),
        ("volume", "L", "mL", 1., 1000.),
        ("time", "h", "s", 1., 3600.),
        ("area", "ha", "m²", 1., 10000.),
        ("angle", "turn", "deg", 1., 360.),
        ("pressure", "bar", "Pa", 1., 100000.),
        ("energy", "Wh", "J", 1., 3600.),
    ] {
        let v = units(&Query(
            json!({"category":category,"from":from,"to":to,"value":x}),
        ))
        .expect("unit categories fixture");
        assert!((v["result"].as_f64().expect("expected number") - result).abs() < 1e-8);
        assert_eq!(
            v["values"].as_object().expect("expected object").len(),
            catalog()[category]
                .as_array()
                .expect("expected array")
                .len()
        );
    }
}
#[test]
fn calculators() {
    for (op, want) in [
        ("and", "2"),
        ("or", "6"),
        ("xor", "4"),
        ("shl", "24"),
        ("shr", "1"),
    ] {
        let v = calc(&Query(
            json!({"mode":"bitwise","op":op,"input":"0b110","other":"0o2"}),
        ))
        .expect("calculators fixture");
        assert_eq!(v["unsigned"], want);
    }
    for (s, flag) in [("NaN", "nan"), ("-Inf", "inf"), ("1e-40", "subnormal")] {
        let v = calc(&Query(json!({"mode":"float","input":s}))).expect("calculators fixture");
        assert_eq!(v["float32"][flag], true);
    }
    let loan = math(&Query(
        json!({"mode":"loan","principal":10000,"annual_rate":5,"months":36}),
    ))
    .expect("calculators fixture");
    assert!(
        (loan["monthly_payment"].as_f64().expect("expected number") - 299.708971).abs() < 0.0001
    );
    let zero = math(&Query(json!({"mode":"percent"}))).expect("calculators fixture");
    assert!(zero["ratio_percent"].is_null() && zero["change_percent"].is_null());
}
