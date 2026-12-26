use super::*;
// Shell syntax is tokenized only. Never expand variables or open named files.
fn words(s: &str) -> Result<Vec<String>> {
    ensure!(!s.contains('\0'), "shell arguments cannot contain NUL");
    let mut it = s.chars();
    let mut out = vec![];
    let mut buf = String::new();
    let mut quote = None;
    let mut started = false;
    while let Some(mut c) = it.next() {
        if c == '\\' && quote != Some('\'') {
            c = it.next().ok_or_else(|| anyhow!("unfinished escape"))?;
            if c == '\r' && it.as_str().starts_with('\n') {
                it.next();
                continue;
            }
            if c == '\n' {
                continue;
            }
            if quote == Some('"') && !matches!(c, '\\' | '$' | '`' | '"') {
                buf.push('\\')
            }
        } else if let Some(q) = quote {
            if q == c {
                quote = None;
                continue;
            }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
            started = true;
            continue;
        } else if matches!(c, ' ' | '\n' | '\t' | '\r') {
            if started {
                out.push(std::mem::take(&mut buf));
                started = false
            }
            continue;
        }
        buf.push(c);
        started = true
    }
    ensure!(quote.is_none(), "unterminated quote");
    if started {
        out.push(buf)
    }
    Ok(out)
}

fn arg(s: &str) -> (&str, Option<&str>) {
    s.split_once('=').map_or((s, None), |(k, v)| (k, Some(v)))
}

fn compose_name(s: &str) -> String {
    if s.as_bytes()[0].is_ascii_digit()
        || matches!(
            s.to_lowercase().as_str(),
            "true" | "false" | "on" | "off" | "yes" | "no" | "y" | "n" | "null"
        )
    {
        literal(s)
    } else {
        s.into()
    }
}

pub(super) fn docker_compose(q: &Query) -> Result<Value> {
    let args = words(&q.s("input").replace("\r\n", "\n"))?;
    ensure!(
        args.len() >= 3 && args[0] == "docker" && args[1] == "run",
        "expected docker run IMAGE"
    );
    let mut args = args[2..].iter().map(String::as_str).peekable();
    let mut fields: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut volumes = std::collections::BTreeSet::new();
    let mut warnings = vec![];
    let valid = Regex::new("^[a-zA-Z0-9][a-zA-Z0-9_.-]*$")?;
    while let Some(a) = args.next_if(|s| s.starts_with('-')) {
        let (mut flag, mut value) = arg(a);
        if flag.len() > 2
            && matches!(
                flag.get(..2),
                Some("-p" | "-e" | "-v" | "-w" | "-u" | "-l" | "-m")
            )
        {
            flag = &a[..2];
            value = Some(&a[2..])
        }
        let key = match flag {
            "--" => break,
            "-d" | "--detach" => continue,
            "--read-only" => {
                let v = value.unwrap_or("true");
                ensure!(
                    matches!(v, "true" | "false"),
                    "expected boolean for --read-only"
                );
                fields.insert("read_only", vec![v]);
                continue;
            }
            "--name" => "container_name",
            "-p" | "--publish" => "ports",
            "-e" | "--env" => "environment",
            "-v" | "--volume" => "volumes",
            "--restart" => "restart",
            "--network" => "network_mode",
            "-w" | "--workdir" => "working_dir",
            "-u" | "--user" => "user",
            "--entrypoint" => "entrypoint",
            "--label" | "-l" => "labels",
            "--cap-add" => "cap_add",
            "-m" | "--memory" => "mem_limit",
            "--cpus" => "cpus",
            _ => {
                warnings.push(format!("Unmapped flag {flag}"));
                if value.is_none()
                    && matches!(
                        flag,
                        "--hostname"
                            | "-h"
                            | "--platform"
                            | "--dns"
                            | "--add-host"
                            | "--env-file"
                            | "--mount"
                            | "--device"
                            | "--security-opt"
                            | "--pull"
                            | "--log-driver"
                            | "--cap-drop"
                            | "--pid"
                            | "--shm-size"
                    )
                {
                    args.next();
                }
                continue;
            }
        };
        let v = value
            .or_else(|| args.next())
            .ok_or_else(|| anyhow!("missing value for {flag}"))?;
        if key == "volumes" {
            if let Some((name, _)) = v.split_once(':') {
                if valid.is_match(name) && !(name.len() == 1 && v.contains('\\')) {
                    volumes.insert(name);
                }
            }
        }
        fields.entry(key).or_default().push(v)
    }
    let image = args
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing image"))?;
    let name = fields
        .get("container_name")
        .and_then(|a| a.last())
        .copied()
        .unwrap_or("app");
    ensure!(valid.is_match(name), "invalid container name");
    let quote = |s: &str| literal(&s.replace('$', "$$"));
    let mut out = format!(
        "services:\n  {}:\n    image: {}\n",
        compose_name(name),
        quote(image)
    );
    if args.peek().is_some() {
        fields.insert("command", args.collect());
    }
    const ORDER: &str = "container_name restart network_mode working_dir user mem_limit cpus read_only ports environment volumes labels cap_add entrypoint command";
    for k in ORDER.split_whitespace() {
        let Some(v) = fields.get(k) else { continue };
        out += &format!("    {k}:");
        match k {
            "ports" | "environment" | "volumes" | "labels" | "cap_add" | "command"
            | "entrypoint" => {
                for s in v {
                    out += "\n      - ";
                    out += &quote(s)
                }
            }
            "read_only" => {
                out.push(' ');
                out += v[0]
            }
            _ => {
                out.push(' ');
                out += &quote(v.last().ok_or_else(|| anyhow!("missing compose value"))?)
            }
        }
        out.push('\n')
    }
    if !volumes.is_empty() {
        out += "volumes:\n";
        for k in volumes {
            out += &format!("  {}: {{}}\n", compose_name(k))
        }
    }
    Ok(json!({"output":out,"warnings":warnings}))
}

pub(super) fn quote(v: &str) -> Result<String> {
    ensure!(!v.contains('\0'), "shell arguments cannot contain NUL");
    Ok(format!("'{}'", v.replace('\'', "'\\''")))
}

fn ps(s: &str) -> String {
    // Keep multiline arguments on one command line. Literal quotes suppress
    // variable interpolation and backtick expansion, including in URLs.
    let multiline = s.contains(['\r', '\n']);
    let mut out = if multiline { "('" } else { "'" }.to_owned();
    for c in s.chars() {
        if c == '\n' || c == '\r' {
            out.push_str(if c == '\n' {
                "' + [char]10 + '"
            } else {
                "' + [char]13 + '"
            });
            continue;
        }
        if "'‘’‚‛".contains(c) {
            out.push(c)
        }
        out.push(c)
    }
    out + if multiline { "')" } else { "'" }
}

fn header(k: &str) -> String {
    let mut up = true;
    k.chars()
        .map(|c| {
            let v = if up {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            };
            up = c == '-';
            v
        })
        .collect()
}

pub(super) fn curl(q: &Query) -> Result<Value> {
    let args = words(q.s("input").trim())?;
    ensure!(
        args.len() >= 2 && args[0] == "curl",
        "expected curl and a URL"
    );
    let mut args = args[1..].iter().map(String::as_str);
    let (mut target, mut method, mut follow, mut insecure) = ("", "", false, false);
    let mut headers = BTreeMap::<String, String>::new();
    let mut parts = vec![];
    while let Some(a) = args.next() {
        match a {
            // All four target clients negotiate compression automatically.
            "--compressed" => continue,
            "--location" | "-L" | "-Lk" | "-kL" => {
                follow = true;
                insecure |= matches!(a, "-Lk" | "-kL");
                continue;
            }
            "--insecure" | "-k" => {
                insecure = true;
                continue;
            }
            _ if !a.starts_with('-') => {
                ensure!(target.is_empty(), "only one URL supported");
                target = a;
                continue;
            }
            _ => (),
        }
        let (key, v) = if !a.starts_with("--") && a.len() > 2 && a.is_char_boundary(2) {
            (&a[..2], Some(&a[2..]))
        } else {
            arg(a)
        };
        let v = v
            .or_else(|| args.next())
            .ok_or_else(|| anyhow!("missing option value"))?;
        match key {
            "-X" | "--request" => {
                ensure!(!v.is_empty(), "missing request method");
                method = v;
            }
            "-H" | "--header" => {
                let (k, v) = v
                    .split_once(':')
                    .filter(|(k, _)| !k.is_empty())
                    .ok_or_else(|| anyhow!("expected header name: value"))?;
                ensure!(
                    hyper::header::HeaderName::from_bytes(k.as_bytes()).is_ok()
                        && hyper::header::HeaderValue::from_bytes(v.as_bytes()).is_ok(),
                    "invalid HTTP header"
                );
                headers.insert(header(k), v.trim().into());
            }
            "-u" | "--user" => {
                headers.insert(
                    "Authorization".into(),
                    format!("Basic {}", BASE64.encode(v.as_bytes())),
                );
            }
            "-b" | "--cookie" => {
                headers.insert("Cookie".into(), v.into());
            }
            "-A" | "--user-agent" => {
                headers.insert("User-Agent".into(), v.into());
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-urlencode" => {
                ensure!(
                    key == "--data-raw" || !v.starts_with('@'),
                    "file uploads are unsupported"
                );
                parts.push(if key == "--data-urlencode" {
                    let (k, val) = v.split_once('=').unwrap_or(("", v));
                    let val = url_escape(val).replace('+', "%20");
                    if k.is_empty() {
                        val
                    } else {
                        format!("{k}={val}")
                    }
                } else {
                    v.into()
                })
            }
            _ => bail!("unsupported option {key}"),
        }
    }
    ensure!(
        !target.chars().any(char::is_control)
            && target
                .split_once("://")
                .is_some_and(|(_, h)| !h.starts_with('/'))
            && url::Url::parse(target)
                .is_ok_and(|u| u.has_host() && matches!(u.scheme(), "http" | "https")),
        "expected HTTP or HTTPS URL"
    );
    if method.is_empty() {
        method = if parts.is_empty() { "GET" } else { "POST" }
    }
    ensure!(
        hyper::Method::from_bytes(method.as_bytes()).is_ok(),
        "net/http: invalid method {method:?}"
    );
    ensure!(
        headers
            .values()
            .all(|v| hyper::header::HeaderValue::from_bytes(v.as_bytes()).is_ok()),
        "invalid HTTP header value"
    );
    let mut imports = vec!["io", "net/http", "os"];
    let (mut go_body, mut py_body, mut js_body, mut ps_body) = (
        "nil".to_owned(),
        String::new(),
        String::new(),
        String::new(),
    );
    if !parts.is_empty() {
        headers
            .entry("Content-Type".into())
            .or_insert_with(|| "application/x-www-form-urlencoded".into());
        imports.push("strings");
        let body = parts.join("&");
        let b = literal(&body);
        go_body = format!("strings.NewReader({b})");
        py_body = format!(", data={b}.encode('utf-8')");
        js_body = format!(",\n  body: {b}");
        ps_body = format!(" -Body {}", ps(&body))
    }
    let mut client = "\tclient := &http.Client{}\n".to_owned();
    if !follow {
        client+="\tclient.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }\n";
        ps_body += " -MaximumRedirection 0"
    }
    if insecure {
        imports.insert(0, "crypto/tls");
        client+="\tclient.Transport = &http.Transport{TLSClientConfig: &tls.Config{InsecureSkipVerify: true}}\n";
        ps_body += " -SkipCertificateCheck"
    }
    let (m, u) = (literal(method), literal(target));
    let mut go = "package main\n\nimport (\n".to_owned();
    for import in imports {
        go += &format!("\t\"{import}\"\n")
    }
    go+=&format!(")\n\nfunc main() {{\n\treq, err := http.NewRequest({m}, {u}, {go_body})\n\tif err != nil {{\n\t\tpanic(err)\n\t}}\n");
    let mut powershell = "$headers = @{\n".to_owned();
    for (k, v) in &headers {
        if k == "Host" {
            go += &format!("\treq.Host = {}\n", literal(v))
        } else {
            go += &format!("\treq.Header.Set({}, {})\n", literal(k), literal(v))
        }
        powershell += &format!("  {} = {}\n", ps(k), ps(v))
    }
    go += &client;
    go+="\n\tres, err := client.Do(req)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tdefer res.Body.Close()\n\tio.Copy(os.Stdout, res.Body)\n}\n";
    powershell += &format!(
        "}}\nInvoke-RestMethod -Uri {} -Method {} -Headers $headers{ps_body}",
        ps(target),
        ps(method)
    );
    let h = json_escape(serde_json::to_string_pretty(&headers)?);
    let boolean = |v| if v { "True" } else { "False" };
    let python=format!("import requests\n\nresponse = requests.request({m}, {u}, headers={h}{py_body}, allow_redirects={}, verify={})\nprint(response.text)",boolean(follow),boolean(!insecure));
    let warning = if insecure {
        "// Fetch cannot disable TLS certificate verification.\n"
    } else {
        ""
    };
    let redirect = if follow { "follow" } else { "manual" };
    let javascript=format!("{warning}fetch({u}, {{\n  method: {m},\n  headers: {h},\n  redirect: \"{redirect}\"{js_body}\n}}).then(r => r.text()).then(console.log).catch(console.error);");
    Ok(json!({"go":go,"python":python,"javascript":javascript,"powershell":powershell}))
}

#[test]
fn snippets() {
    let v = curl(&Query(
        json!({"input":"curl -Lk -XPUT -u u:p --data-urlencode 'q=a b' https://example.org"}),
    ))
    .expect("snippets fixture");
    for s in v.as_object().expect("expected object").values() {
        let s = s.as_str().expect("expected string");
        assert!(s.contains("Basic dTpw") && s.contains("q=a%20b"))
    }
    assert!(curl(&Query(json!({"input":"curl -d @secret https://x"}))).is_err());
    let v = docker_compose(&Query(
        json!({"input":"docker run --rm -v cache:/data alpine echo '$MSG'"}),
    ))
    .expect("snippets fixture");
    assert!(v["output"]
        .as_str()
        .expect("expected string")
        .contains("$$MSG"))
}
