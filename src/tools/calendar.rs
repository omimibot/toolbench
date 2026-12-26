use super::*;
use jiff::{tz::TimeZone, Timestamp};
fn parse(s: &str, now: Timestamp, zones: bool) -> Result<Timestamp> {
    let s = s.trim();
    if s.is_empty() || zones && s.eq_ignore_ascii_case("now") {
        return Ok(now);
    }
    if let Ok(n) = s.parse::<i64>() {
        let millis = if zones {
            s.trim_start_matches(['+', '-']).len() > 10
        } else {
            s.trim_start_matches('-').len() >= 13
        };
        return Ok(if millis {
            Timestamp::from_millisecond(n)?
        } else {
            Timestamp::from_second(n)?
        });
    }
    let invalid = || {
        if zones {
            return anyhow!("expected ISO 8601, Unix seconds or milliseconds, or now");
        }
        let input = ascii::go_quote(s);
        if let Some(date) = s
            .get(..10)
            .filter(|s| s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-')
        {
            if date[5..]
                .get(..2)
                .is_some_and(|m| m.parse::<u8>().is_ok_and(|x| !(1..=12).contains(&x)))
            {
                return anyhow!("parsing time {input}: month out of range");
            }
            if s.len() > 10 {
                return anyhow!(
                    "parsing time {input}: extra text: {}",
                    ascii::go_quote(&s[10..])
                );
            }
            return anyhow!("parsing time {input}: day out of range");
        }
        anyhow!("parsing time {input} as \"2006-01-02\": cannot parse {input} as \"2006\"")
    };
    let pattern = if zones {
        r"(?-u)^[0-9]{4}-\d\d-\d\d(T\d\d:\d\d(:\d\d([.,][0-9]+)?)?(Z|[+-]\d\d:\d\d)?)?$"
    } else {
        r"(?-u)^[0-9]{4}-\d\d-\d\d(T\d\d:\d\d|[T ]\d\d:\d\d:\d\d([.,][0-9]+)?(Z|[+-]\d\d:?\d\d)?)?$"
    };
    if !Regex::new(pattern)?.is_match(s) || s.contains(' ') && s[11..].contains(['Z', '+', '-']) {
        return Err(invalid());
    }
    let mut date = s.replace(',', ".");
    if date.len() == 10 {
        date += "T00:00"
    }
    if let Some(i) = date.find('.') {
        let n = date[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
        if n > 9 {
            date.replace_range(i + 10..i + 1 + n, "")
        }
    }
    date.parse()
        .or_else(|_| format!("{date}Z").parse())
        .map_err(|_| invalid())
}

pub(super) fn time(q: &Query) -> Result<Value> {
    let t = parse(q.s("input"), Timestamp::now(), false)?;
    Ok(json!({
        "unix": t.as_nanosecond().div_euclid(1_000_000_000),
        "milliseconds": t.as_nanosecond().div_euclid(1_000_000),
        "utc": t.to_string()
    }))
}

fn rfc(t: &jiff::Zoned) -> String {
    let mut s = t.strftime("%FT%T%.f").to_string();
    if t.offset().seconds() == 0 {
        s.push('Z')
    } else {
        s.push_str(&t.strftime("%:z").to_string())
    }
    s
}

pub(super) fn timezones(q: &Query) -> Result<Value> {
    let now = Timestamp::now();
    let t = parse(q.s("input"), now, true)?;
    let utc = t.to_zoned(TimeZone::UTC);
    let mut zones = vec![];
    for name in [
        "UTC",
        "Asia/Shanghai",
        "Asia/Tokyo",
        "Asia/Singapore",
        "Europe/London",
        "Europe/Berlin",
        "America/New_York",
        "America/Chicago",
        "America/Los_Angeles",
        "Australia/Sydney",
    ] {
        let z = t.in_tz(name)?;
        zones.push(json!({
            "zone": name,
            "local": z.strftime("%F %T").to_string(),"rfc3339":rfc(&z),
            "offset": z.strftime("%:z").to_string(),
            "day_delta": z.date().cmp(&utc.date()) as i8,
            "business_hours": (9..18).contains(&z.hour())&&z.weekday().to_monday_one_offset()<=5,
            "fallback": false
        }));
    }
    let mut out = json!({"zones":zones});
    if !q.s("other").trim().is_empty() {
        let b = parse(q.s("other"), now, true)?;
        let seconds = (t.as_nanosecond() - b.as_nanosecond()).abs();
        let days = (seconds / 86400000000000) as i64;
        let start = t
            .min(b)
            .to_zoned(TimeZone::UTC)
            .weekday()
            .to_monday_zero_offset() as i64;
        let business = days / 7 * 5 + (0..days % 7).filter(|i| (start + i) % 7 < 5).count() as i64;
        let sec = seconds as f64 / 1e9;
        out["diff"] = json!({
            "days": days,
            "weeks": days/7,
            "remainder_days": days%7,
            "business_days": business,
            "seconds": sec,
            "minutes": sec/60.,
            "hours": sec/3600.
        });
    }
    Ok(out)
}

fn field(s: &str, lo: usize, hi: usize, names: &str) -> Option<Vec<bool>> {
    let mut out = vec![false; hi + 1];
    let num = |x: &str| {
        names
            .split_whitespace()
            .position(|v| v.eq_ignore_ascii_case(x))
            .map(|i| i + lo)
            .or_else(|| {
                x.parse::<u16>()
                    .ok()
                    .map(usize::from)
                    .filter(|_| !x.starts_with('+'))
            })
    };
    for part in s.split(',') {
        let (base, step) = if let Some((a, b)) = part.split_once('/') {
            if b.starts_with('+') {
                return None;
            }
            (a, b.parse::<u16>().ok()? as usize)
        } else {
            (part, 1)
        };
        let (a, b) = if base == "*" {
            (lo, hi)
        } else if let Some((a, b)) = base.split_once('-') {
            (num(a)?, num(b)?)
        } else {
            (num(base)?, if part.contains('/') { hi } else { num(base)? })
        };
        if step == 0 || step > hi || a < lo || a > b || b > hi {
            return None;
        }
        for n in (a..=b).step_by(step) {
            out[n] = true
        }
    }
    Some(out)
}

pub(super) fn cron(q: &Query) -> Result<Value> {
    schedule(q.s("input"), Timestamp::now())
}

fn describe(label: &str, field: &str) -> String {
    if field == "*" {
        return format!("every {label}");
    }
    if let Some(step) = field.strip_prefix("*/").filter(|s| !s.contains(',')) {
        return if step == "1" {
            format!("every {label}")
        } else {
            let plural = if label == "day of month" {
                "days of the month".into()
            } else {
                format!("{label}s")
            };
            format!("every {step} {plural}")
        };
    }
    let values = field
        .replace('-', " through ")
        .replace('/', " step ")
        .replace(',', ", ");
    format!("{label} {values}")
}

fn schedule(expr: &str, now: Timestamp) -> Result<Value> {
    let expr = match expr.trim() {
        "@hourly" => "0 * * * *",
        "@daily" => "0 0 * * *",
        "@weekly" => "0 0 * * 0",
        "@monthly" => "0 0 1 * *",
        s => s,
    };
    let bad = "expected five cron fields or six with leading seconds or @hourly, @daily, @weekly, @monthly";
    ensure!(expr.len() <= 512, bad);
    let p: Vec<_> = expr.split_whitespace().collect();
    let (seconds, p) = match p.as_slice() {
        [seconds, fields @ ..] if fields.len() == 5 => (Some(*seconds), fields),
        fields if fields.len() == 5 => (None, fields),
        _ => bail!(bad),
    };
    let sec = field(seconds.unwrap_or("0"), 0, 59, "")
        .ok_or_else(|| anyhow!("invalid cron seconds (range 0–59)"))?;
    let mut f = vec![];
    let mut desc = vec![];
    for (i, (label, lo, hi, names)) in [
        ("minute", 0, 59, ""),
        ("hour", 0, 23, ""),
        ("day of month", 1, 31, ""),
        (
            "month",
            1,
            12,
            "jan feb mar apr may jun jul aug sep oct nov dec",
        ),
        ("weekday", 0, 7, "sun mon tue wed thu fri sat"),
    ]
    .into_iter()
    .enumerate()
    {
        f.push(
            field(p[i], lo, hi, names).ok_or_else(|| {
                anyhow!("invalid cron {label} field {:?} (range {lo}–{hi})", p[i])
            })?,
        );
        desc.push(describe(label, p[i]));
    }
    let or = !p[2].starts_with('*') && !p[4].starts_with('*');
    if or {
        desc[4] += " (or day of month)"
    }
    // February has at most 29 days, even across a leap-century boundary.
    // A restricted weekday may independently match under cron's OR rule.
    let max_days = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    ensure!(
        or || max_days
            .iter()
            .enumerate()
            .any(|(i, &max)| f[3][i + 1] && f[2][1..=max].contains(&true)),
        "no matching calendar date for day of month and month"
    );
    let summary = if let (Ok(m), Ok(h), Ok(s)) = (
        p[0].parse::<u8>(),
        p[1].parse::<u8>(),
        seconds.unwrap_or("0").parse::<u8>(),
    ) {
        let suffix = seconds.map_or_else(String::new, |_| format!(":{s:02}"));
        format!("At {h:02}:{m:02}{suffix} UTC · {}", desc[2..].join(" · "))
    } else if expr == "0 * * * *" {
        "At the start of every hour (UTC)".into()
    } else {
        if let Some(s) = seconds {
            desc.insert(0, describe("second", s));
        }
        format!("UTC · {}", desc.join(" · "))
    };
    let utc = now.to_zoned(TimeZone::UTC);
    let mut day = utc.date();
    let last = day.year() + 50;
    let mut runs = vec![];
    let local = TimeZone::system();
    while day.year() <= last {
        let idx = day.weekday().to_sunday_zero_offset() as usize;
        let w = f[4][idx] || idx == 0 && f[4][7];
        let d = f[2][day.day() as usize];
        if f[3][day.month() as usize] && (d && w || or && (d || w)) {
            for h in (0..24).filter(|&i| f[1][i]) {
                for m in (0..60).filter(|&i| f[0][i]) {
                    if day == utc.date() && (h, m) < (utc.hour() as usize, utc.minute() as usize) {
                        continue;
                    }
                    for second in (0..60).filter(|&i| sec[i]) {
                        let t = day
                            .at(h as i8, m as i8, second as i8, 0)
                            .to_zoned(TimeZone::UTC)?
                            .timestamp();
                        if t > now {
                            let local_time = rfc(&t.to_zoned(local.clone()));
                            runs.push(json!({"utc":t.to_string(),"local":local_time}));
                            if runs.len() == 10 {
                                return Ok(json!({"runs":runs,"summary":summary}));
                            }
                        }
                    }
                }
            }
        }
        day = day.tomorrow()?;
    }
    bail!("no matching calendar date")
}

#[test]
fn calendar_rules() {
    let now = "2024-01-01T00:00:00Z".parse().expect("parse test input");
    assert_eq!(
        schedule("0 0 29 2 *", now).expect("calendar rules fixture")["runs"][0]["utc"],
        "2024-02-29T00:00:00Z"
    );
    assert!(schedule("0 0 31 2 *", now).is_err());
    let z = timezones(&Query(
        json!({"input":"2024-03-08T14:00:00Z","other":"2024-03-11T14:30:00Z"}),
    ))
    .expect("calendar rules fixture");
    assert_eq!(z["diff"]["business_days"], 1);
    assert_eq!(z["zones"][6]["offset"], "-05:00");
}

#[test]
fn seconds_and_leap_century() -> Result<()> {
    let now = "2096-02-29T00:00:00Z".parse()?;
    let leap = schedule("0 0 29 feb *", now)?;
    assert_eq!(leap["runs"][0]["utc"], "2104-02-29T00:00:00Z");
    let next = schedule("5,20-50/10 0 0 * * *", now)?;
    assert_eq!(next["runs"][0]["utc"], "2096-02-29T00:00:05Z");
    assert_eq!(next["runs"][2]["utc"], "2096-02-29T00:00:30Z");
    let spring = schedule("0 7 * * *", "2024-03-09T07:00:00Z".parse()?)?;
    let t: Timestamp = spring["runs"][0]["utc"]
        .as_str()
        .expect("UTC run")
        .parse()?;
    assert_eq!(
        rfc(&t.in_tz("America/New_York")?),
        "2024-03-10T03:00:00-04:00"
    );
    Ok(())
}
