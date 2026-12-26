use super::*;
type Rgb = [f64; 3];
fn parse(s: &str, bg: Rgb) -> Result<Rgb> {
    let s = s.trim().to_lowercase();
    let bad = "expected #rgb, #rrggbb, #rrggbbaa, rgb(0–255, …) or hsl(0–360, 0–100%, 0–100%)";
    if let Some(hex) = s.strip_prefix('#') {
        ensure!(matches!(hex.len(), 3 | 6 | 8) && hex.is_ascii(), bad);
        let hex = if hex.len() == 3 {
            hex.chars().flat_map(|c| [c, c]).collect()
        } else {
            hex.to_owned()
        };
        let b = HEXLOWER.decode(hex.as_bytes()).map_err(|_| anyhow!(bad))?;
        let alpha = f64::from(*b.get(3).unwrap_or(&255)) / 255.;
        return Ok(std::array::from_fn(|i| {
            alpha * b[i] as f64 + (1. - alpha) * bg[i]
        }));
    }
    let re = Regex::new(
        r"^(rgb|hsl)\(\s*([0-9]+(?:\.[0-9]+)?)\s*,\s*([0-9]+(?:\.[0-9]+)?%?)\s*,\s*([0-9]+(?:\.[0-9]+)?%?)\s*\)$",
    )?;
    let m = re.captures(&s).ok_or_else(|| anyhow!(bad))?;
    let mut c = [0.; 3];
    for (i, x) in c.iter_mut().enumerate() {
        let v = &m[i + 2];
        ensure!(v.ends_with('%') == (i > 0 && &m[1] == "hsl"), bad);
        *x = v.trim_end_matches('%').parse()?
    }
    if &m[1] == "rgb" {
        ensure!(c.iter().all(|&x| x <= 255.), bad);
        return Ok(c);
    }
    let [h, s, l] = c;
    ensure!(h <= 360. && s <= 100. && l <= 100., bad);
    let l = l / 100.;
    Ok([0., 8., 4.].map(|n| {
        let k = (n + h / 30.) % 12.;
        255. * (l - s / 100. * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.))
    }))
}

fn hex(c: Rgb) -> String {
    format!("#{}", HEXUPPER.encode(&c.map(|v| v.round() as u8)))
}

fn lum(c: Rgb) -> f64 {
    c.into_iter()
        .zip([0.2126, 0.7152, 0.0722])
        .fold(0., |sum, (x, w)| {
            let x = x / 255.;
            let linear = if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            };
            linear.mul_add(w, sum)
        })
}

pub(super) fn color(q: &Query) -> Result<Value> {
    let bg = parse(
        if q.s("other").is_empty() {
            "#fff"
        } else {
            q.s("other")
        },
        [255.; 3],
    )?;
    let c = parse(q.s("input"), bg)?;
    let [x, y, z] = c.map(|v| v / 255.);
    let v = x.max(y).max(z);
    let a = x.min(y).min(z);
    let (d, l) = (v - a, (v + a) / 2.);
    let (h, s, t) = if d > 0. {
        let h = if v == x {
            (y - z) / d
        } else if v == y {
            2. + (z - x) / d
        } else {
            4. + (x - y) / d
        };
        (
            (h * 60. + 360.) % 360.,
            d / if l <= 0.5 { v + a } else { (1. - v) + (1. - a) },
            d / v,
        )
    } else {
        (0., 0., 0.)
    };
    let (u, w) = (lum(c), lum(bg));
    let ratio = (u.max(w) + 0.05) / (u.min(w) + 0.05);
    let palette: Vec<_> = (-4i32..=4)
        .map(|i| hex(c.map(|b| b * (1. - i.abs() as f64 / 5.) + 51. * i.max(0) as f64)))
        .collect();
    Ok(json!({
        "hex": hex(c),
        "background": hex(bg),
        "rgb": format!("rgb({:.0}, {:.0}, {:.0})",c[0],c[1],c[2]),
        "hsl": format!("hsl({h:.1}, {:.1}%, {:.1}%)",s*100.,l*100.),
        "hsv": format!("hsv({h:.1}, {:.1}%, {:.1}%)",t*100.,v*100.),
        "luminance": u,
        "ratio": ratio,
        "AA normal": ratio>=4.5,
        "AA large": ratio>=3.,
        "AAA normal": ratio>=7.,
        "AAA large": ratio>=4.5,
        "palette": palette
    }))
}

#[test]
fn contrast() {
    for (s, w) in [
        ("#abc", "#AABBCC"),
        ("#00000080", "#7F7F7F"),
        ("hsl(240,100%,50%)", "#0000FF"),
    ] {
        assert_eq!(hex(parse(s, [255.; 3]).expect("contrast fixture")), w)
    }
}
