use super::*;
use flate2::read::MultiGzDecoder;
use std::io::{BufRead, BufReader};
type Counts = BTreeMap<String, usize>;
fn rank(m: Counts) -> Vec<Value> {
    let mut v = m.into_iter().collect::<Vec<_>>();
    v.sort_by_key(|e| std::cmp::Reverse(e.1));
    v.into_iter()
        .take(20)
        .map(|(k, n)| json!({"Name":k,"Count":n}))
        .collect()
}
#[derive(Default, serde::Serialize)]
#[serde(rename_all = "PascalCase")]
struct Bucket {
    time: String,
    lines: usize,
    errors: usize,
    rate: f64,
}
pub(super) fn logs(q: &Query, ctf: bool) -> Result<Value> {
    const MAX_LOG: usize = 64 << 20;
    let source = if q.s("path").is_empty() {
        q.open()?
    } else {
        let f = regular(q.s("path"))?;
        ensure!(
            f.metadata()?.len() <= MAX_LOG as u64,
            "log file exceeds 64 MiB"
        );
        Box::new(f)
    };
    let mut rd = BufReader::new(source.take(MAX_LOG as u64 + 1));
    let mut reader: Box<dyn BufRead + '_> = if rd.fill_buf()?.starts_with(&[31, 139]) {
        Box::new(BufReader::new(MultiGzDecoder::new(rd)))
    } else {
        Box::new(rd)
    };
    let (mut levels, mut status, mut templates, mut ips, mut indicators) = (
        Counts::new(),
        Counts::new(),
        Counts::new(),
        Counts::new(),
        Counts::new(),
    );
    let mut flags = vec![];
    let mut timeline = Vec::<Bucket>::new();
    let mut lines = 0;
    let level_re =
        Regex::new(r#"(?i)\b(trace|debug|info|warn(?:ing)?|err(?:or)?|fatal|panic|critical)\b"#)?;
    let status_re =
        Regex::new(r#"(?i)(?:status(?:_code)?["':= ]+|HTTP/[0-9.]+[" ]+)([1-5]\d\d)\b"#)?;
    let number = Regex::new(r#"(?i)\b(?:[a-f\d-]{8,}|\d+)\b"#)?;
    let stamp = Regex::new(r#"\d{4}-\d\d-\d\d[T ]\d\d:\d\d"#)?;
    let ip_re = Regex::new(r#"\b(?:\d{1,3}\.){3}\d{1,3}\b"#)?;
    let rules = [
        (
            "SQLi",
            Regex::new(r#"(?i)union\s+(?:all\s+)?select|or\s+['"]?1['"]?=['"]?1|sleep\("#)?,
        ),
        ("LFI", Regex::new(r#"\.\.[/\\]|/etc/passwd"#)?),
        (
            "CMDi",
            Regex::new(r#"(?i)(?:;|&&|\||\$\()\s*(?:id|whoami|cat|curl|wget|bash|sh)\b"#)?,
        ),
        (
            "XSS",
            Regex::new(r#"(?i)<script|javascript:|on(?:error|load)="#)?,
        ),
        (
            "scanner",
            Regex::new(r#"(?i)sqlmap|nikto|nmap|gobuster|dirbuster|nuclei|masscan"#)?,
        ),
    ];
    let mut remaining = MAX_LOG;
    let mut buf = vec![];
    loop {
        buf.clear();
        if reader.by_ref().take(2 << 20).read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(buf.len())
            .ok_or_else(|| anyhow!("expanded log exceeds 64 MiB"))?;
        ensure!(lines < 1_000_000, "log exceeds one million lines");
        ensure!(
            buf.len() < 2 << 20 || buf.last() == Some(&10),
            "log line {} exceeds 2 MiB",
            lines + 1
        );
        if buf.last() == Some(&10) {
            buf.pop();
        }
        if buf.last() == Some(&13) {
            buf.pop();
        }
        lines += 1;
        let text = String::from_utf8_lossy(&buf);
        let line = &*text;
        if ctf {
            let decoded = codecs::unescape(&buf).unwrap_or_default();
            let decoded = String::from_utf8_lossy(&decoded);
            let mut hits = 0;
            for (k, re) in &rules {
                if re.is_match(line) || decoded != line && re.is_match(&decoded) {
                    *indicators.entry(k.to_string()).or_default() += 1;
                    hits += 1
                }
            }
            if flags.len() < 200 {
                let found = binary::hunt(&buf);
                hits += found.len();
                flags.extend(found.into_iter().take(200 - flags.len()))
            }
            if hits > 0 {
                if let Some(ip) = ip_re
                    .find(line)
                    .map(|m| m.as_str())
                    .filter(|i| i.parse::<std::net::Ipv4Addr>().is_ok())
                {
                    if ips.len() < 50000 || ips.contains_key(ip) {
                        *ips.entry(ip.into()).or_default() += hits
                    }
                }
            }
            continue;
        }
        let obj = if line.starts_with('{') {
            serde_json::from_str::<Value>(line).unwrap_or_default()
        } else {
            Value::Null
        };
        let msg = obj["msg"]
            .as_str()
            .or_else(|| obj["message"].as_str())
            .unwrap_or(line);
        let lvl = level_re
            .find(obj["level"].as_str().unwrap_or(line))
            .map_or("", |m| m.as_str())
            .to_ascii_lowercase();
        let level = match lvl.as_str() {
            "" => "other",
            "warning" => "warn",
            "err" => "error",
            v => v,
        };
        *levels.entry(level.to_string()).or_default() += 1;
        let mut bad = matches!(level, "error" | "fatal" | "panic" | "critical");
        if let Some(m) = status_re.captures(line) {
            *status.entry(m[1].to_string()).or_default() += 1;
            bad |= m[1].starts_with('5')
        }
        let t = stamp.find(line).map_or("", |m| m.as_str());
        if timeline.len() < 2000
            && timeline
                .last()
                .is_none_or(|b| b.time != t || t.is_empty() && b.lines >= 100)
        {
            timeline.push(Bucket {
                time: t.to_string(),
                ..Default::default()
            })
        }
        let b = timeline.last_mut().expect("first line creates a bucket");
        b.lines += 1;
        if bad {
            b.errors += 1;
            let key = number
                .replace_all(
                    &stamp.replace_all(&msg[..msg.floor_char_boundary(512)], "<time>"),
                    "#",
                )
                .into_owned();
            if templates.len() < 10000 || templates.contains_key(&key) {
                *templates.entry(key).or_default() += 1
            }
        }
        b.rate = b.errors as f64 / b.lines as f64;
    }
    Ok(if ctf {
        json!({"lines":lines,"flags":flags,"indicators":indicators,"suspicious_ips":rank(ips)})
    } else {
        json!({"lines":lines,"levels":levels,"status":status,"timeline":timeline,"templates":rank(templates)})
    })
}
#[test]
fn gzip_and_indicators() -> Result<()> {
    use std::io::Write;
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    z.write_all(
        b"{\"level\":\"error\",\"msg\":\"bad 123\",\"status\":500}\nlevel=info status=200\n",
    )?;
    let v = logs(&Query(json!({"data":BASE64.encode(&z.finish()?)})), false)?;
    assert_eq!(v["templates"][0]["Name"], "bad #");
    assert_eq!(v["timeline"][0]["Rate"], 0.5);
    let v = logs(
        &Query(
            json!({"input":"127.0.0.1 /../../etc/passwd sqlmap %3Cscript%3E ;id UNION+SELECT ZmxhZ3toaWRkZW59"}),
        ),
        true,
    )?;
    assert_eq!(
        v["indicators"].as_object().expect("expected object").len(),
        5
    );
    assert_eq!(v["flags"][0], "flag{hidden}");
    assert_eq!(
        logs(
            &Query(json!({"input":"flag{a} flag{b} flag{c}\n".repeat(70)})),
            true
        )?["flags"]
            .as_array()
            .expect("expected array")
            .len(),
        200
    );
    Ok(())
}

#[test]
fn unicode_window_and_line_budget() -> Result<()> {
    let msg = format!("error {}雪", "x".repeat(505));
    let report = logs(&Query(json!({"input":msg})), false)?;
    assert_eq!(
        report["templates"][0]["Name"].as_str().map(str::len),
        Some(511)
    );
    let line = "x".repeat(2 << 20);
    assert!(logs(&Query(json!({"input":line})), false).is_err());
    Ok(())
}
