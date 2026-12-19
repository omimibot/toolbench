pub mod atomic_write;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as native;
#[cfg(windows)]
mod windows;
use serde_json::{json, Value};
use std::{env, path::PathBuf};
#[cfg(windows)]
use windows as native;

pub const OS: &str = if cfg!(target_os = "macos") {
    "darwin"
} else {
    env::consts::OS
};
pub fn arch() -> &'static str {
    match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        "x86" => "386",
        a => a,
    }
}
pub fn which(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
        .find(|p| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            }
            #[cfg(windows)]
            {
                p.is_file()
            }
        })
}
pub fn system() -> Value {
    let cwd = env::current_dir()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut tools = json!({});
    for name in "reproof unpackguard ignoreproof dupsweep siftlog waitkit ctfkit".split_whitespace()
    {
        tools[name] = json!(which(name).is_some());
    }
    json!({
        "hostname": native::hostname(),
        "os": OS,
        "arch": arch(),
        "cpus": native::cpus(),
        "go": env!("RUST_VERSION"),
        "cwd": cwd,
        "heap": crate::memory::heap().0,
        "rss": native::rss(),
        "disks": native::disks(&cwd),
        "tools": tools
    })
}
#[derive(serde::Serialize)]
struct Port {
    #[serde(rename = "Protocol")]
    protocol: String,
    #[serde(rename = "Address")]
    address: String,
    #[serde(rename = "Process")]
    process: String,
    #[serde(rename = "Port")]
    port: u16,
    #[serde(rename = "PID")]
    pid: u32,
}
pub fn ports() -> Value {
    let mut ports = native::ports();
    ports.sort_by_key(|p| p.port);
    json!({"ports":ports})
}
pub(crate) use native::rss;
#[cfg(windows)]
pub(crate) use windows::owned;

#[cfg(not(any(windows, target_os = "linux")))]
mod native {
    use super::*;
    pub fn ports() -> Vec<Port> {
        vec![]
    }
    pub fn hostname() -> String {
        std::process::Command::new("hostname")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    }
    pub fn cpus() -> usize {
        std::thread::available_parallelism().map_or(1, usize::from)
    }
    pub fn disks(_: &str) -> Vec<Value> {
        vec![]
    }
    pub fn rss() -> u64 {
        0
    }
}
#[cfg(any(windows, test))]
fn netstat(text: &str) -> Vec<Port> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<_> = line.split_whitespace().collect();
            if f.len() < 4
                || !(f[0] == "UDP" || f[0] == "TCP" && f.len() >= 5 && f[3] == "LISTENING")
            {
                return None;
            }
            let (a, b) = f[1].rsplit_once(':')?;
            Some(Port {
                protocol: f[0].into(),
                address: a.trim_matches(['[', ']']).into(),
                port: b.parse().ok()?,
                process: String::new(),
                pid: f.last()?.parse().unwrap_or_default(),
            })
        })
        .collect()
}

#[test]
fn netstat_only_lists_listeners_and_udp() {
    let ports=netstat("TCP 127.0.0.1:1234 0.0.0.0:0 LISTENING 42\nTCP [::1]:99 [::1]:81 ESTABLISHED 55\nUDP [::]:5353 *:* 33\nUDP bad *:* 2");
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0].pid, 42);
    assert_eq!(ports[1].address, "::");
    assert_eq!(ports[1].port, 5353);
}
