use crate::{
    config,
    memory::{CleanRequest, Manager, Policy},
    platform, server,
};
use std::{
    env,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const HELP: &str = "Usage: toolbench [flags]
  --addr 127.0.0.1:0    Loopback address
  --open                Open default browser
  --app                 Launch standalone browser
  --no-open             Disable launch
  --autoclean           Enable background cleanup
  --mem-threshold N     RAM threshold percent (50-95)
  --mem-interval N      Interval in minutes (1-1440)
  --clean-now           Run cleanup and exit
  --dry-run             Preview --clean-now
  --pin-window PATH     Controlled pin image
  --pin-opacity N       Pin opacity (20-100)
  --pin-title TITLE     Pin window title
  --doctor              Environment and memory diagnostics
  --list-tools          List workspaces and tool IDs
  --version             Show version
  --help                Show usage";
#[derive(Default)]
struct Flags {
    addr: String,
    open: bool,
    app: bool,
    no_open: bool,
    auto: bool,
    threshold: f64,
    interval: i64,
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
            "addr" => f.addr = val()?,
            "open" => f.open = boolean()?,
            "no-open" => f.no_open = boolean()?,
            "app" => f.app = boolean()?,
            "autoclean" => f.auto = boolean()?,
            "mem-threshold" => {
                f.threshold = val()?.parse().map_err(|_| "invalid --mem-threshold")?
            }
            "mem-interval" => f.interval = val()?.parse().map_err(|_| "invalid --mem-interval")?,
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
fn tkinter() -> bool {
    let Ok(mut child) = Command::new("python3")
        .args(["-I", "-c", "import tkinter"])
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
fn doctor() {
    println!(
        "OS {} · Arch {} · Rust {}",
        platform::OS,
        platform::arch(),
        env!("RUST_VERSION")
    );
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
    println!("Config directory {} {status}", path.display());
    for name in ["yt-dlp", "ffmpeg", "reproof", "python3"] {
        println!(
            "{name} {}",
            platform::which(name)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "unavailable".into())
        );
    }
    println!(
        "tkinter {}",
        if tkinter() {
            "available"
        } else {
            "unavailable"
        }
    );
    println!("Memory telemetry\n{}", crate::memory::telemetry())
}
fn pin(path: &Path, opacity: i64, title: &str) -> std::io::Result<()> {
    let invalid = || std::io::Error::other("invalid controlled pin path or opacity");
    let dir = path.parent().ok_or_else(invalid)?;
    if !(20..=100).contains(&opacity)
        || dir.parent() != Some(env::temp_dir().as_path())
        || !dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("toolbench-pin-"))
        || path != dir.join("image.png")
        || !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err(invalid());
    }
    let mut file = std::fs::OpenOptions::new();
    file.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = file.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    let mut data = vec![];
    file.take((16 << 20) + 1).read_to_end(&mut data)?;
    if data.len() > 16 << 20
        || data.len() < 33
        || !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
    {
        return Err(invalid());
    }
    let w = u32::from_be_bytes(data[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(data[20..24].try_into().unwrap());
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 25_000_000 {
        return Err(invalid());
    }
    #[cfg(not(windows))]
    let mut cmd = {
        let mut cmd = Command::new("python3");
        cmd.args([
            "-I",
            "-c",
            include_str!("pin.py"),
            &opacity.to_string(),
            title,
        ]);
        cmd
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            include_str!("pin.ps1"),
        ])
        .env("PIN_TITLE", title)
        .env("PIN_OPACITY", opacity.to_string());
        cmd
    };
    let mut child = cmd.stdin(Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(&data)?;
    if child.wait()?.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("pin window failed"))
    }
}
fn error(code: u8, e: impl std::fmt::Display) -> u8 {
    eprintln!("{e}");
    code
}
pub async fn run() -> u8 {
    let f = match parse(env::args().skip(1)) {
        Ok(f) => f,
        Err(e) => return error(2, e),
    };
    if f.help {
        return error(0, HELP);
    }
    if f.doctor {
        doctor();
        return 0;
    }
    if f.list {
        let spaces = match server::assets::registry() {
            Ok(v) => v,
            Err(e) => return error(1, e),
        };
        for space in spaces.as_array().unwrap() {
            println!(
                "{} ({})",
                space["label"].as_str().unwrap(),
                space["id"].as_str().unwrap()
            );
            for tool in space["tools"].as_array().unwrap() {
                println!("  {}", tool["id"].as_str().unwrap())
            }
        }
        return 0;
    }
    if let Some(path) = f.pin {
        return pin(Path::new(&path), f.opacity, &f.title).map_or_else(|e| error(1, e), |_| 0);
    }
    if f.version {
        println!("toolbench {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if f.threshold != 0. && !(50.0..=95.0).contains(&f.threshold) {
        return error(2, "invalid --mem-threshold: must be between 50 and 95");
    }
    if !(0..=1440).contains(&f.interval) {
        return error(2, "invalid --mem-interval: must be between 1 and 1440");
    }
    let path = config::policy_path();
    let mut p = Policy::load(path.as_deref());
    p.enabled |= f.auto;
    if f.threshold != 0. {
        p.threshold_percent = f.threshold
    }
    if f.interval != 0 {
        p.interval_minutes = f.interval;
        if f.threshold != 0. {
            p.mode = "both".into()
        } else if f.auto {
            p.mode = "interval".into()
        }
    }
    let mgr = Manager::new(p, path);
    if f.clean {
        println!(
            "{:#}",
            mgr.clean(
                "cli",
                CleanRequest {
                    dry_run: f.dry,
                    ..Default::default()
                }
            )
        );
        return 0;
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
