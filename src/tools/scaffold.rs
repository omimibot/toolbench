use super::*;
fn rules(key: &str) -> Result<&str> {
    Ok(match key {
        "go" => "bin/ coverage.out *.test *.exe *.prof",
        "rust" => "target/ **/*.rs.bk",
        "python" => {
            "__pycache__/ *.py[cod] .venv/ .pytest_cache/ .mypy_cache/ *.egg-info/ build/ dist/"
        }
        "node" => "node_modules/ npm-debug.log* yarn-error.log* .next/ coverage/ build/ dist/",
        "java" => "*.class *.jar target/ build/ .gradle/",
        "cpp" => "*.o *.obj *.so *.a *.dll *.exe build/ cmake-build-*/ CMakeFiles/ CMakeCache.txt",
        "docker" => "docker-compose.override.yml compose.override.yaml .docker/",
        "linux" => "*~ .Trash-*/ .directory",
        "macos" => ".DS_Store .AppleDouble .LSOverride ._*",
        "windows" => "Thumbs.db Desktop.ini $RECYCLE.BIN/",
        "vscode" => ".vscode/ *.code-workspace",
        "jetbrains" => ".idea/ *.iml *.iws",
        _ => bail!("unknown stack preset"),
    })
}

pub(super) fn gitignore(q: &Query) -> Result<Value> {
    let mut seen = HashSet::new();
    let mut groups = vec![];
    for key in q.0["presets"].as_array().into_iter().flatten() {
        let k = key.as_str().unwrap_or_default();
        let lines = rules(k)?
            .split_whitespace()
            .filter(|s| seen.insert(*s))
            .collect::<Vec<_>>();
        if !lines.is_empty() {
            groups.push(format!("# {k}\n{}", lines.join("\n")))
        }
    }
    ensure!(!groups.is_empty(), "select at least one preset");
    Ok(json!({"output":groups.join("\n\n")+"\n"}))
}

fn host(s: &str) -> bool {
    s.len() <= 253
        && s.split('.').all(|x| {
            (1..=63).contains(&x.len())
                && !x.starts_with('-')
                && !x.ends_with('-')
                && x.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

pub(super) fn nginx(q: &Query) -> Result<Value> {
    let (domain, mode, upstream) = (q.s("domain"), q.s("mode"), q.s("upstream"));
    ensure!(host(domain), "invalid domain");
    ensure!(
        matches!(mode, "proxy" | "spa" | "static"),
        "invalid server mode"
    );
    if mode == "proxy" || !upstream.is_empty() {
        ensure!(
            upstream
                .rsplit_once(':')
                .is_some_and(|(h, p)| !p.starts_with('+')
                    && p.parse::<u16>().is_ok_and(|p| p != 0)
                    && (host(h)
                        || h.strip_prefix('[')
                            .and_then(|x| x.strip_suffix(']'))
                            .is_some_and(|ip| ip.parse::<std::net::Ipv6Addr>().is_ok()))),
            "expected upstream host:port"
        )
    }
    let tls = q.b("tls");
    let mut out = String::new();
    if tls {
        out+=&format!("server {{\n    listen 80;\n    server_name {domain};\n    return 301 https://{domain}$request_uri;\n}}\n\n")
    }
    out += "server {\n";
    let mut line = |s: &str| {
        out += "    ";
        out += s;
        out.push('\n')
    };
    if tls {
        line("listen 443 ssl;");
        let dir = format!("/etc/letsencrypt/live/{domain}");
        line(&format!("ssl_certificate {dir}/fullchain.pem;"));
        line(&format!("ssl_certificate_key {dir}/privkey.pem;"));
        line("ssl_protocols TLSv1.2 TLSv1.3;")
    } else {
        line("listen 80;")
    }
    line(&format!("server_name {domain};"));
    if q.b("security_headers") {
        line("add_header X-Content-Type-Options nosniff always;");
        line("add_header X-Frame-Options SAMEORIGIN always;");
        line("add_header Referrer-Policy strict-origin-when-cross-origin always;");
        if tls {
            line("add_header Strict-Transport-Security 'max-age=31536000' always;")
        }
    }
    if q.b("gzip") {
        line("gzip on;");
        line("gzip_vary on;");
        line("gzip_types text/css application/javascript application/json image/svg+xml;")
    }
    if mode == "proxy" {
        line("location / {");
        line(&format!("    proxy_pass http://{upstream};"));
        line("    proxy_http_version 1.1;");
        for h in [
            "Host $host",
            "X-Real-IP $remote_addr",
            "X-Forwarded-For $proxy_add_x_forwarded_for",
            "X-Forwarded-Proto $scheme",
        ] {
            line(&format!("    proxy_set_header {h};"))
        }
        if q.b("websocket") {
            line("    proxy_set_header Upgrade $http_upgrade;");
            line("    proxy_set_header Connection 'upgrade';")
        }
    } else {
        line(&format!("root /var/www/{domain};"));
        line("index index.html;");
        line("location / {");
        line(&format!(
            "    try_files $uri $uri/ {};",
            if mode == "spa" { "/index.html" } else { "=404" }
        ))
    }
    line("}");
    Ok(json!({"output":out+"}\n"}))
}

fn assignments(s: &str) -> impl Iterator<Item = (usize, Option<(&str, &str)>)> {
    s.split('\n').enumerate().filter_map(|(i, s)| {
        let s = s.trim();
        if s.is_empty() || s.starts_with('#') {
            return None;
        }
        let pair = s
            .strip_prefix("export ")
            .unwrap_or(s)
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .filter(|(k, _)| {
                k.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && k.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
            });
        Some((i + 1, pair))
    })
}

pub(super) fn env_diff(q: &Query) -> Result<Value> {
    let mut warnings = vec![];
    let mut parse = |label: &str, key: &str| {
        let mut values = BTreeMap::new();
        for (i, pair) in assignments(q.s(key)) {
            let mut warn = |msg: &str| warnings.push(format!("{label} line {i}: {msg}"));
            let Some((k, mut v)) = pair else {
                warn("invalid assignment");
                continue;
            };
            if values.contains_key(k) {
                warn(&format!("duplicate key {k}"))
            }
            if v.starts_with(['\'', '"']) {
                let mut it = v.char_indices();
                let quote = it.next().expect("value starts with a quote").1;
                let mut closed = false;
                while let Some((i, c)) = it.next() {
                    if c == quote {
                        v = &v[1..i];
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        it.next();
                    }
                }
                if !closed {
                    warn(&format!("unterminated quote for {k}"))
                }
            } else {
                if let Some((j, _)) = v
                    .match_indices('#')
                    .find(|(j, _)| *j == 0 || v[..*j].ends_with([' ', '\t']))
                {
                    v = v[..j].trim()
                }
                if v.contains([' ', '\t']) {
                    warn(&format!("unquoted space in {k}"))
                }
            }
            values.insert(k, v);
        }
        values
    };
    let a = parse("A", "input");
    let b = parse("B", "other");
    let (mut missing, mut added, mut changed) = (vec![], vec![], vec![]);
    let mut out = String::new();
    for k in a
        .keys()
        .chain(b.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        match (a.get(k), b.get(k)) {
            (None, _) => added.push(k),
            (_, None) => missing.push(k),
            (x, y) if x != y => changed.push(k),
            _ => (),
        }
        out += k;
        out += "=REDACTED\n"
    }
    Ok(json!({"output":out,"missing":missing,"added":added,"changed":changed,"warnings":warnings}))
}

pub(super) fn template(q: &Query) -> Result<Value> {
    let s = q.s("data");
    let mut data = json!({});
    if s.trim_start().starts_with('{') {
        data = document::decode(s)?;
        ensure!(data.is_object(), "expected JSON object")
    } else {
        for (i, pair) in assignments(s) {
            let (k, mut v) = pair.ok_or_else(|| anyhow!("invalid assignment on line {i}"))?;
            if v.len() >= 2 && v.starts_with(['\'', '"']) && v.ends_with(&v[..1]) {
                v = &v[1..v.len() - 1]
            }
            data[k] = json!(v)
        }
    }
    let re = Regex::new(r"(?-u:\{\{\s*([\w-]+(?:\.[\w-]+)*)\s*\}\}|\$\{([\w-]+(?:\.[\w-]+)*)\})")?;
    let template = q.s("template");
    let mut out = String::new();
    let (mut count, mut last) = (0, 0);
    let mut missing = vec![];
    let mut seen = HashSet::new();
    let bad = "rendered output exceeds 4 MiB";
    for m in re.find_iter(template) {
        let key = m.as_str().trim_matches(['$', '{', '}']).trim();
        out += &template[last..m.start()];
        last = m.end();
        if let Some(v) = key.split('.').try_fold(&data, |o, k| o.get(k)) {
            if let Some(s) = v.as_str() {
                out += s
            } else {
                out += &json_escape(v.to_string())
            }
            count += 1
        } else {
            if seen.insert(key) {
                missing.push(key)
            }
            out += m.as_str()
        }
        ensure!(out.len() <= 4 << 20, bad)
    }
    ensure!(
        !q.b("strict") || missing.is_empty(),
        "missing keys: {}",
        missing.join(", ")
    );
    out += &template[last..];
    ensure!(out.len() <= 4 << 20, bad);
    Ok(json!({"output":out,"replaced_count":count,"missing_keys":missing}))
}

#[test]
fn safe_scaffolds() {
    for h in ["host;", "a\n", "-a", "$host", "a{"] {
        assert!(!host(h))
    }
    let v = env_diff(&Query(
        json!({"input":"export TOKEN=hidden\nX=1\nX=2","other":"TOKEN=secret value"}),
    ))
    .expect("safe scaffolds fixture");
    assert_eq!(v["warnings"].as_array().expect("expected array").len(), 2);
    assert!(!v.to_string().contains("hidden"));
    let v=template(&Query(json!({"template":"{{ user.id }} ${X} {{a}} {{a}}","data":r#"{"user":{"id":9007199254740993},"X":"{{a}}"}"#}))).expect("safe scaffolds fixture");
    assert_eq!(v["output"], "9007199254740993 {{a}} {{a}} {{a}}")
}
