use super::*;
pub(super) fn run(path: &str, q: &Query) -> Result<Value> {
    match path {
        "security/regex-test" => test_regex(q),
        "security/regex" => risk(q.s("input")),
        "security/ignore" => ignore(q),
        _ => headers(q),
    }
}
fn test_regex(q: &Query) -> Result<Value> {
    let (pattern, flags, input, repl) = (
        q.s("pattern"),
        q.s("flags"),
        q.s("input"),
        q.s("replacement"),
    );
    ensure!(
        pattern.len() <= 4096
            && flags.len() <= 3
            && flags.chars().all(|c| "ims".contains(c))
            && repl.len() <= 4096,
        "invalid flags or pattern/replacement too long"
    );
    let re = regex::RegexBuilder::new(pattern)
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .build()?;
    ensure!(re.captures_len() <= 65, "maximum 64 capture groups");
    let mut matches = vec![];
    let mut preview = String::new();
    let mut last = 0;
    let mut total = 0;
    let mut truncated = false;
    for cap in re.captures_iter(input) {
        if matches.len() == 500 {
            truncated = true;
            break;
        }
        let mut groups = vec![];
        for (i, name) in re.capture_names().enumerate() {
            let name = name.unwrap_or_default();
            let (a, b, v) = cap.get(i).map_or((-1, -1, ""), |m| {
                (m.start() as i64, m.end() as i64, m.as_str())
            });
            total += v.len() + name.len();
            ensure!(total <= 4 << 20, "captures too large");
            groups.push(json!({"number":i,"name":name,"start":a,"end":b,"value":v}))
        }
        let m = cap.get(0).expect("capture zero is the entire match");
        matches.push(json!({"start":m.start(),"end":m.end(),"groups":groups}));
        preview.push_str(&input[last..m.start()]);
        ensure!(
            preview.len() + m.len() * repl.matches('$').count() <= 8 << 20,
            "replacement preview too large"
        );
        cap.expand(repl, &mut preview);
        last = m.end()
    }
    preview.push_str(&input[last..]);
    Ok(json!({"matches":matches,"truncated":truncated,"preview":preview}))
}
async fn reproof(s: &str) -> Option<Value> {
    use tokio::io::AsyncReadExt;
    let mut child = tokio::process::Command::new("reproof")
        .args(["--format", "json", "--", s])
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut v = vec![];
    child
        .stdout
        .take()?
        .take((4 << 20) + 1)
        .read_to_end(&mut v)
        .await
        .ok()?;
    if v.len() > 4 << 20 {
        return None;
    }
    child.wait().await.ok()?;
    serde_json::from_slice(&v).ok()
}
fn risk(s: &str) -> Result<Value> {
    ensure!(s.len() <= 8192, "pattern too long");
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        if let Ok(Some(v)) = rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(4), reproof(s)).await
        }) {
            return Ok(json!({"engine":"reproof","report":v}));
        }
    }
    use regex_syntax::ast::{Ast, RepetitionKind, RepetitionRange};
    let mut warnings = vec![];
    let Ok(ast) = regex_syntax::ast::parse::Parser::new().parse(s) else {
        return Ok(
            json!({"engine":"static heuristic","risk":null,"warnings":["Invalid or unsupported pattern. Risk unknown."]}),
        );
    };
    let mut pending = vec![(&ast, false)];
    while let Some((node, repeated)) = pending.pop() {
        if warnings.len() >= 64 {
            break;
        }
        match node {
            Ast::Group(g) => pending.push((&g.ast, repeated)),
            Ast::Concat(c) => pending.extend(c.asts.iter().map(|a| (a, repeated))),
            Ast::Repetition(r) => {
                let variable = match r.op.kind {
                    RepetitionKind::Range(RepetitionRange::Exactly(_)) => false,
                    RepetitionKind::Range(RepetitionRange::Bounded(lo, hi)) => lo != hi,
                    _ => true,
                };
                if repeated && variable {
                    warnings.push(format!(
                        "nested quantifier at byte {}",
                        r.op.span.start.offset
                    ))
                }
                pending.push((
                    &r.ast,
                    repeated || variable && !matches!(r.op.kind, RepetitionKind::ZeroOrOne),
                ))
            }
            Ast::Alternation(a) => {
                if repeated {
                    let mut parts = a
                        .asts
                        .iter()
                        .map(|p| &s[p.span().start.offset..p.span().end.offset])
                        .collect::<Vec<_>>();
                    parts.sort_unstable();
                    if parts.windows(2).any(|w| w[1].starts_with(w[0])) {
                        warnings.push(format!(
                            "overlapping alternatives at byte {}",
                            a.span.start.offset
                        ))
                    }
                }
                pending.extend(a.asts.iter().map(|a| (a, repeated)))
            }
            _ => (),
        }
    }
    Ok(json!({"engine":"static heuristic","risk":!warnings.is_empty(),"warnings":warnings}))
}
fn ignore(q: &Query) -> Result<Value> {
    let mut sets = BTreeMap::new();
    if q.s("path").is_empty() {
        sets.insert(".gitignore", q.s("input").to_string());
        sets.insert("comparison", q.s("other").to_string());
    } else {
        for name in [".gitignore", ".dockerignore", ".npmignore"] {
            let p = Path::new(q.s("path")).join(name);
            if p.try_exists()? {
                let b = Query(json!({"path":p})).read()?;
                sets.insert(name, String::from_utf8_lossy(&b).into_owned());
            }
        }
        ensure!(!sets.is_empty(), "no ignore files found")
    }
    let mut all = BTreeMap::<&str, usize>::new();
    let mut rules = BTreeMap::<&str, Vec<&str>>::new();
    let mut dead = vec![];
    let mut why = json!({});
    let target = q.s("target").trim_matches('/');
    for (&name, s) in &sets {
        let mut excluded = HashSet::new();
        let mut unique = HashSet::new();
        let mut last = "";
        let mut ignored = false;
        for line in s
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            if unique.insert(line) {
                rules.entry(name).or_default().push(line);
                *all.entry(line).or_default() += 1
            }
            let neg = line.starts_with('!');
            let raw = line.strip_prefix('!').unwrap_or(line);
            let p = raw.trim_matches('/');
            if neg
                && name != ".dockerignore"
                && p.match_indices('/')
                    .any(|(i, _)| excluded.contains(&p[..i]))
            {
                dead.push(format!("{name} {line}"));
                continue;
            }
            if neg {
                excluded.remove(p);
            } else {
                excluded.insert(p);
            }
            let single = p.starts_with("**/") || !p.contains('/') && !raw.starts_with('/');
            let Ok(pat) = Pattern::new(p.strip_prefix("**/").unwrap_or(p), false) else {
                continue;
            };
            let mut end = 0;
            for part in target.split('/') {
                end += part.len();
                let v = if single { part } else { &target[..end] };
                end += 1;
                if pat.matches(v) || p.ends_with("/**") && v.starts_with(&p[..p.len() - 2]) {
                    last = line;
                    ignored = !neg;
                    break;
                }
            }
        }
        why[name] = json!({"ignored":ignored,"rule":last})
    }
    let mut drift = json!({});
    for (k, mut v) in rules {
        v.retain(|r| all[r] < sets.len());
        if !v.is_empty() {
            drift[k] = json!(v)
        }
    }
    Ok(json!({"drift":drift,"dead_negations":dead,"explain":why}))
}
const MEDIA: &[(&str, &str)] = &[
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("md", "text/markdown"),
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("gz", "application/gzip"),
    ("wasm", "application/wasm"),
    ("png", "image/png"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("svg", "image/svg+xml"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("ico", "image/x-icon"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("m4a", "audio/mp4"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("ogg", "audio/ogg"),
    ("woff2", "font/woff2"),
    ("bin", "application/octet-stream"),
];
fn headers(q: &Query) -> Result<Value> {
    let mut s = q.s("input").trim();
    match q.s("mode") {
        "status" => {
            let status = s
                .parse::<u16>()
                .ok()
                .and_then(|n| hyper::StatusCode::from_u16(n).ok())
                .ok_or_else(|| anyhow!("unknown status code"))?;
            let desc = match status.as_u16() {
                413 => "Request Entity Too Large",
                414 => "Request URI Too Long",
                416 => "Requested Range Not Satisfiable",
                418 => "I'm a teapot",
                422 => "Unprocessable Entity",
                _ => status
                    .canonical_reason()
                    .ok_or_else(|| anyhow!("unknown status code"))?,
            };
            return Ok(json!({"status":status.as_u16(),"description":desc}));
        }
        "mime" => {
            let lower = s.to_lowercase();
            let key = lower.strip_prefix('.').unwrap_or(&lower);
            let mime = MEDIA.iter().find(|(k, _)| *k == key).map_or_else(
                || key.split(';').next().unwrap_or_default().trim(),
                |(_, v)| *v,
            );
            let mut exts = MEDIA
                .iter()
                .filter(|(_, v)| *v == mime)
                .map(|(k, _)| format!(".{k}"))
                .collect::<Vec<_>>();
            exts.sort();
            ensure!(!exts.is_empty(), "unknown extension or MIME type");
            return Ok(json!({"mime":mime,"extensions":exts}));
        }
        "" | "headers" => (),
        _ => bail!("unknown reference mode"),
    }
    if s.starts_with("HTTP/") {
        s = s.split_once('\n').map_or("", |(_, s)| s)
    }
    let mut h = BTreeMap::<String, Vec<String>>::new();
    let mut last = String::new();
    for line in s.lines().take_while(|l| !l.is_empty()) {
        let err = "invalid HTTP headers";
        if line.starts_with([' ', '\t']) {
            let v = h
                .get_mut(&last)
                .and_then(|v| v.last_mut())
                .ok_or_else(|| anyhow!(err))?;
            ensure!(hyper::header::HeaderValue::from_str(line).is_ok(), "{err}");
            v.push(' ');
            v.push_str(&line.trim().to_ascii_lowercase());
            continue;
        }
        let (k, v) = line.split_once(':').ok_or_else(|| anyhow!(err))?;
        ensure!(
            hyper::header::HeaderName::from_bytes(k.as_bytes()).is_ok()
                && hyper::header::HeaderValue::from_str(v).is_ok(),
            "{err}"
        );
        last = k.to_ascii_lowercase();
        h.entry(last.clone())
            .or_default()
            .push(v.trim().to_ascii_lowercase());
    }
    let get = |k: &str| h.get(&k.to_ascii_lowercase()).map_or("", |v| v[0].as_str());
    let mut score = 0;
    let mut findings = vec![];
    let mut add = |name: &str, weight, pass: bool, advice: &str| {
        let pass = pass
            && (name == "Set-Cookie"
                || h.get(&name.to_ascii_lowercase())
                    .is_some_and(|v| v.len() == 1));
        let status = if pass {
            score += weight;
            "pass"
        } else if get(name).is_empty() {
            "missing"
        } else {
            "weak"
        };
        findings.push(json!({"header":name,"status":status,"advice":if pass{""}else{advice}}))
    };
    let csp = get("Content-Security-Policy");
    let restricted = csp.split(';').any(|d| {
        let mut f = d.split_whitespace();
        matches!(f.next(), Some("default-src" | "script-src")) && f.next().is_some()
    });
    let age = get("Strict-Transport-Security")
        .split(';')
        .filter_map(|s| s.split_once('='))
        .rfind(|(k, _)| k.trim() == "max-age")
        .and_then(|(_, v)| v.trim().parse::<i64>().ok())
        .unwrap_or_default();
    let pp = get("Permissions-Policy");
    let cookies = h.get("set-cookie").map_or(&[][..], Vec::as_slice);
    let secure = cookies.iter().all(|s| {
        let mut parts = s.split(';');
        let valid = parts
            .next()
            .unwrap_or_default()
            .split_once('=')
            .is_some_and(|(k, _)| !k.is_empty() && !k.contains(' '));
        let attrs = parts.map(str::trim).collect::<Vec<_>>();
        valid
            && attrs.contains(&"httponly")
            && attrs.contains(&"secure")
            && attrs
                .iter()
                .any(|a| matches!(*a, "samesite=lax" | "samesite=strict" | "samesite=none"))
    });
    add("Content-Security-Policy", 25,restricted&&!csp.contains('*')&&!csp.contains("'unsafe-"),"Restrict default-src or script-src to trusted sources. Avoid wildcards, unsafe-inline and unsafe-eval.");
    add(
        "Strict-Transport-Security",
        15,
        age >= 31536000,
        "Serve over HTTPS and set max-age to at least 31536000 once ready.",
    );
    add(
        "X-Frame-Options",
        10,
        matches!(get("X-Frame-Options"), "deny" | "sameorigin"),
        "Use DENY or SAMEORIGIN and configure CSP frame-ancestors.",
    );
    add(
        "X-Content-Type-Options",
        10,
        get("X-Content-Type-Options") == "nosniff",
        "Set nosniff and serve correct MIME types.",
    );
    add(
        "Referrer-Policy",
        10,
        matches!(
            get("Referrer-Policy"),
            "no-referrer" | "same-origin" | "strict-origin" | "strict-origin-when-cross-origin"
        ),
        "Use strict-origin-when-cross-origin or no-referrer.",
    );
    add(
        "Permissions-Policy",
        10,
        pp.contains("=(") && pp.ends_with(')') && !pp.contains('*'),
        "Restrict unused features, for example camera=(), microphone=().",
    );
    add(
        "Cross-Origin-Opener-Policy",
        10,
        get("Cross-Origin-Opener-Policy") == "same-origin",
        "Use same-origin where compatible with popup flows.",
    );
    add(
        "Set-Cookie",
        10,
        secure,
        "Set HttpOnly, Secure and an explicit SameSite on each session cookie.",
    );
    if cookies.is_empty() {
        findings.last_mut().expect("Set-Cookie finding just added")["status"] =
            json!("not applicable")
    }
    let grade = match score {
        90.. => "A",
        80.. => "B",
        70.. => "C",
        60.. => "D",
        50.. => "E",
        _ => "F",
    };
    Ok(json!({"score":score,"grade":grade,"findings":findings}))
}
#[test]
fn regex_limits() -> Result<()> {
    for s in ["(a+)+$", "(a|aa)*"] {
        assert_eq!(risk(s)?["risk"], true)
    }
    let v = test_regex(&Query(
        json!({"pattern":"^(?P<n>a)(.)","flags":"ims","input":"é\nA\n","replacement":"$2$n"}),
    ))?;
    assert_eq!(v["preview"], "é\n\nA");
    assert_eq!(v["matches"][0]["start"], 3);
    let v = test_regex(&Query(json!({"pattern":"a","input":"a".repeat(501)})))?;
    assert_eq!(v["truncated"], true);
    assert_eq!(v["preview"], "a");
    for q in [
        json!({"pattern":"("}),
        json!({"flags":"g"}),
        json!({"pattern":"(.*)","input":"a".repeat(100000),"replacement":"$1".repeat(1000)}),
    ] {
        assert!(test_regex(&Query(q)).is_err())
    }
    Ok(())
}
#[test]
fn headers_and_ignore() -> Result<()> {
    let h="HTTP/2 200\r\nContent-Security-Policy: default-src 'self'\nstrict-transport-security: max-age=31536000; includeSubDomains\nX-Frame-Options: DENY\nX-Content-Type-Options: nosniff\nReferrer-Policy: no-referrer\nPermissions-Policy: camera=()\nCross-Origin-Opener-Policy: same-origin\nSet-Cookie: id=x; HttpOnly; Secure; SameSite=Lax";
    assert_eq!(headers(&Query(json!({"input":h})))?["score"], 100);
    assert_eq!(
        headers(&Query(json!({"input":format!("{h}\nSet-Cookie: bad=1")})))?["score"],
        90
    );
    let m = ignore(&Query(
        json!({"input":"dist/\n!dist/a\n*.env","other":"*.env","target":"dist/a"}),
    ))?;
    assert_eq!(m["explain"][".gitignore"]["ignored"], true);
    assert_eq!(m["drift"][".gitignore"], json!(["dist/", "!dist/a"]));
    Ok(())
}
