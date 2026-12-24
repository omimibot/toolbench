use crate::{
    config,
    memory::{CleanRequest, Manager, Policy},
    platform, server,
};
use std::{
    env,
    io::IsTerminal,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const HELP: &str = "Usage: toolbench [server flags] | <command> [--json]

Commands
  --doctor              Environment and memory diagnostics
  --list-tools          List workspaces and tool IDs
  --clean-now           Run one memory cleanup
  --dry-run             Preview --clean-now without making changes
  --clean-link URL      Print the canonical or cleaned URL offline
  --inspect-pdf PATH    Inspect a local PDF (up to 32 MiB)
  --json                Print compact JSON for the commands above
  --version             Show version
  --help, -h            Show usage

Server and window options
  --port N              Loopback port (0 selects a free port)
  --addr 127.0.0.1:0    Loopback address
  --open                Open default browser
  --app                 Launch standalone browser
  --no-open             Disable launch
  --autoclean           Enable background cleanup
  --mem-threshold N     RAM threshold percent (50-95)
  --mem-interval N      Interval in minutes (1-1440)
  --pin-window PATH     Controlled pin image
  --pin-opacity N       Pin opacity (20-100)
  --pin-title TITLE     Pin window title

Exit codes: 0 success, 1 runtime error, 2 usage error";
#[derive(Default)]
struct Flags {
    addr: String,
    open: bool,
    app: bool,
    no_open: bool,
    auto: bool,
    threshold: Option<f64>,
    interval: Option<i64>,
    json: bool,
    link: Option<String>,
    pdf: Option<String>,
    clean: bool,
    dry: bool,
    pin: Option<String>,
    opacity: i64,
    title: String,
    doctor: bool,
    list: bool,
    version: bool,
    help: bool,
}
fn parse(mut args: impl Iterator<Item = String>) -> Result<Flags, String> {
    let mut f = Flags {
        addr: "127.0.0.1:0".into(),
        opacity: 100,
        title: "Toolbench".into(),
        ..Default::default()
    };
    while let Some(arg) = args.next() {
        if arg == "--" && args.next().is_none() {
            break;
        }
        let name = arg
            .strip_prefix("--")
            .or_else(|| arg.strip_prefix('-'))
            .ok_or("unexpected positional argument")?;
        let (k, v) = name
            .split_once('=')
            .map_or((name, None), |(k, v)| (k, Some(v)));
        let mut val = || {
            v.map(String::from)
                .or_else(|| args.next())
                .ok_or_else(|| format!("missing value for --{k}"))
        };
        let boolean = || match v.unwrap_or("true") {
            "true" | "TRUE" | "True" | "1" | "T" | "t" => Ok(true),
            "false" | "FALSE" | "False" | "0" | "F" | "f" => Ok(false),
            _ => Err(format!("invalid boolean for --{k}")),
        };
        match k {
            "help" | "h" => {
                f.help = true;
                break;
            }
            "port" => {
                let port = val()?
                    .parse::<u16>()
                    .map_err(|_| "invalid --port: expected 0–65535")?;
                f.addr = format!("127.0.0.1:{port}");
            }
            "json" => f.json = boolean()?,
            "clean-link" | "inspect-pdf" => {
                let input = val()?;
                if input.is_empty() || (v.is_none() && input.starts_with("--")) {
                    return Err(format!("missing value for --{k}"));
                }
                if k == "clean-link" {
                    f.link = Some(input)
                } else {
                    f.pdf = Some(input)
                }
            }
            "addr" => f.addr = val()?,
            "open" => f.open = boolean()?,
            "no-open" => f.no_open = boolean()?,
            "app" => f.app = boolean()?,
            "autoclean" => f.auto = boolean()?,
            "mem-threshold" => {
                f.threshold = Some(val()?.parse().map_err(|_| "invalid --mem-threshold")?)
            }
            "mem-interval" => {
                f.interval = Some(val()?.parse().map_err(|_| "invalid --mem-interval")?)
            }
            "clean-now" => f.clean = boolean()?,
            "dry-run" => f.dry = boolean()?,
            "pin-window" => f.pin = Some(val()?),
            "pin-opacity" => f.opacity = val()?.parse().map_err(|_| "invalid --pin-opacity")?,
            "pin-title" => f.title = val()?,
            "doctor" => f.doctor = boolean()?,
            "list-tools" => f.list = boolean()?,
            "version" => f.version = boolean()?,
            _ => return Err(format!("unknown flag: {arg}")),
        }
    }
    Ok(f)
}
fn start(name: &str, args: &[&str]) -> std::io::Result<()> {
    let mut child = Command::new(name)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
fn launch(url: &str, app: bool) -> std::io::Result<()> {
    if app {
        let mut names:Vec<String>="google-chrome google-chrome-stable chromium chromium-browser microsoft-edge chrome msedge".split_whitespace().map(String::from).collect();
        if cfg!(windows) {
            for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                if let Some(dir) = env::var_os(key) {
                    for path in [
                        "Google/Chrome/Application/chrome.exe",
                        "Microsoft/Edge/Application/msedge.exe",
                        "Chromium/Application/chrome.exe",
                    ] {
                        names.push(Path::new(&dir).join(path).display().to_string())
                    }
                }
            }
        }
        for name in names {
            if start(&name, &[&format!("--app={url}")]).is_ok() {
                return Ok(());
            }
        }
    }
    match platform::OS {
        "windows" => start("rundll32", &["url.dll,FileProtocolHandler", url]),
        "darwin" => start("open", &[url]),
        _ => start("xdg-open", &[url]),
    }
}
pub(crate) fn tkinter(script: &str) -> bool {
    let Ok(mut child) = Command::new("python3")
        .args(["-I", "-c", script])
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if let Ok(Some(s)) = child.try_wait() {
            return s.success();
        }
        std::thread::sleep(Duration::from_millis(10))
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
fn doctor(json: bool) {
    use serde_json::json;
    let path = config::policy_path()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_default();
    let status = if path.is_dir() {
        "present"
    } else if !path.as_os_str().is_empty() && matches!(path.try_exists(), Ok(false)) {
        "not created"
    } else {
        "unavailable"
    };
    let companions = ["yt-dlp", "ffmpeg", "reproof", "python3"]
        .map(|name| (name, platform::which(name).map(|p| p.display().to_string())))
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
    let tk = tkinter("import tkinter");
    let memory = crate::memory::telemetry();
    if json {
        println!(
            "{}",
            json!({"os":platform::OS,"arch":platform::arch(),"rust":env!("RUST_VERSION"),
            "config":{"directory":path.display().to_string(),"status":status},
            "companions":companions,"tkinter":tk,"memory":memory})
        );
        return;
    }
    println!(
        "OS {} · Arch {} · Rust {}",
        platform::OS,
        platform::arch(),
        env!("RUST_VERSION")
    );
    println!("Config directory {} ({status})", path.display());
    for (name, path) in companions {
        println!("  {name:<10} {}", path.as_deref().unwrap_or("unavailable"));
    }
    println!(
        "  tkinter    {}",
        if tk { "available" } else { "unavailable" }
    );
    if memory["host_metrics_unknown"] == true {
        println!("Host memory unavailable");
    } else {
        println!(
            "Memory {}% used · {} bytes available",
            memory["used_percent"], memory["available_bytes"]
        );
    }
    if let Some(note) = memory["capabilities"]["privilege_note"].as_str() {
        println!("{note}");
    }
}
fn error(code: u8, e: impl std::fmt::Display) -> u8 {
    eprintln!("{e}");
    code
}
fn clean_link(url: &str, json: bool) -> u8 {
    let report = match crate::links::clean_url(url) {
        Ok(v) => v,
        Err(e) => return error(1, e),
    };
    if json {
        println!("{report}");
    } else if let Some(url) = report["canonical"]
        .as_str()
        .or_else(|| report["cleaned"].as_str())
    {
        println!("{url}");
    } else {
        return error(1, "no cleaned URL");
    }
    0
}

fn inspect_pdf(path: &Path, json: bool) -> u8 {
    let report = match crate::pdf::inspect_file(path) {
        Ok(v) => v,
        Err(e) => return error(1, e),
    };
    if json {
        println!("{report}");
    } else {
        println!(
            "PDF {} · {} pages · {} bytes · encrypted: {}",
            report["version"].as_str().unwrap_or("?"),
            report["pages"],
            report["bytes"],
            report["encrypted"]
        );
        if let Some(info) = report["info"].as_object() {
            for (key, value) in info {
                println!("  {key}: {value}");
            }
        }
    }
    0
}

fn list_tools(json: bool) -> u8 {
    #[derive(serde::Deserialize, serde::Serialize)]
    struct Tool {
        id: String,
    }
    #[derive(serde::Deserialize, serde::Serialize)]
    struct Workspace {
        label: String,
        id: String,
        tools: Vec<Tool>,
    }
    let spaces = server::assets::registry().and_then(serde_json::from_value::<Vec<Workspace>>);
    let spaces = match spaces {
        Ok(v) => v,
        Err(e) => return error(1, e),
    };
    if json {
        println!("{}", serde_json::json!(spaces));
        return 0;
    }
    for space in spaces {
        println!("{} ({})", space.label, space.id);
        for tool in space.tools {
            println!("  {}", tool.id)
        }
    }
    0
}

fn clean_now(mgr: &Manager, dry: bool, json: bool) -> u8 {
    let report = mgr.clean(
        "cli",
        CleanRequest {
            dry_run: dry,
            ..Default::default()
        },
    );
    if json {
        println!("{report}");
    } else if !std::io::stdout().is_terminal() {
        // Preserve the original pretty JSON contract for redirected output.
        println!("{report:#}");
    } else {
        let label = if dry {
            "Dry run (eligible only)"
        } else {
            "Cleanup"
        };
        println!(
            "{label} · {} processes · {} temporary files ({} bytes)",
            report["processes_trimmed"], report["temp_files_removed"], report["temp_freed_bytes"]
        );
        if !dry {
            println!(
                "RAM usage {}% → {}% · {} bytes reclaimed",
                report["before_used_percent"],
                report["after_used_percent"],
                report["reclaimed_bytes"]
            );
        }
        for field in ["actions", "notes"] {
            for line in report[field]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
            {
                println!("  {line}");
            }
        }
    }
    0
}

pub async fn run() -> u8 {
    let f = match parse(env::args().skip(1)) {
        Ok(f) => f,
        Err(e) => return error(2, e),
    };
    if f.help {
        println!("{HELP}");
        return 0;
    }
    if f.json || f.link.is_some() || f.pdf.is_some() {
        let commands = [f.link.is_some(), f.pdf.is_some(), f.doctor, f.list, f.clean];
        if commands.into_iter().filter(|active| *active).count() != 1
            || f.version
            || f.pin.is_some()
        {
            return error(2, "choose one supported command (see --help)");
        }
    }
    if let Some(url) = f.link {
        return clean_link(&url, f.json);
    }
    if let Some(path) = f.pdf {
        return inspect_pdf(Path::new(&path), f.json);
    }
    if f.doctor {
        doctor(f.json);
        return 0;
    }
    if f.list {
        return list_tools(f.json);
    }
    if let Some(path) = f.pin {
        return crate::pin::window(Path::new(&path), f.opacity, &f.title)
            .map_or_else(|e| error(1, e), |_| 0);
    }
    if f.version {
        println!("toolbench {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if f.threshold.is_some_and(|n| !(50.0..=95.0).contains(&n)) {
        return error(2, "invalid --mem-threshold: must be between 50 and 95");
    }
    if f.interval.is_some_and(|n| !(1..=1440).contains(&n)) {
        return error(2, "invalid --mem-interval: must be between 1 and 1440");
    }
    let path = config::policy_path();
    let mut p = Policy::load(path.as_deref());
    p.enabled |= f.auto;
    if let Some(n) = f.threshold {
        p.threshold_percent = n
    }
    if let Some(n) = f.interval {
        p.interval_minutes = n;
        if f.threshold.is_some() {
            p.mode = "both".into()
        } else if f.auto {
            p.mode = "interval".into()
        }
    }
    let mgr = Manager::new(p, path);
    if f.clean {
        return clean_now(&mgr, f.dry, f.json);
    }
    server::serve(&f.addr, mgr, |url| {
        println!("{url}");
        if !f.no_open && (f.app || f.open) {
            if let Err(e) = launch(url, f.app) {
                eprintln!("{e}")
            }
        }
    })
    .await
    .map_or_else(|e| error(1, e), |_| 0)
}
