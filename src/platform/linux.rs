use super::*;
use std::{
    collections::{HashMap, HashSet},
    fs,
    net::{Ipv4Addr, Ipv6Addr},
    os::unix::fs::MetadataExt,
};
pub fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_default()
        .trim()
        .to_owned()
}
pub fn cpus() -> usize {
    // SAFETY: An empty cpu_set_t is all zeros. The kernel receives its exact writable size.
    unsafe {
        let mut set = std::mem::zeroed();
        if libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut set) == 0 {
            return libc::CPU_COUNT(&set) as usize;
        }
        libc::sysconf(libc::_SC_NPROCESSORS_ONLN).max(1) as usize
    }
}
pub fn rss() -> u64 {
    let pages = fs::read_to_string("/proc/self/statm")
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    // SAFETY: _SC_PAGESIZE is a valid sysconf query with no pointer arguments.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    pages.saturating_mul(page_size.max(0) as u64)
}
pub fn disks(cwd: &str) -> Vec<Value> {
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut seen = HashSet::new();
    let devices = mounts
        .lines()
        .filter(|line| line.starts_with("/dev/"))
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(|path| path.replace("\\040", " "));
    ["/".into(), cwd.to_owned()]
        .into_iter()
        .chain(devices)
        .filter_map(|path| {
            let dev = fs::metadata(&path).ok()?.dev();
            let p = std::ffi::CString::new(path.as_bytes()).ok()?;
            // SAFETY: An all-zero libc::statfs is valid storage for the output fields.
            let mut s = unsafe { std::mem::zeroed() };
            // SAFETY: p is NUL-terminated and s is writable for the duration of statfs.
            if unsafe { libc::statfs(p.as_ptr(), &mut s) } != 0 || !seen.insert(dev) {
                return None;
            }
            Some(json!({
                "path": path,
                "total": s.f_blocks * s.f_bsize as u64,
                "available": s.f_bavail * s.f_bsize as u64
            }))
        })
        .collect()
}
fn address(s: &str) -> Option<String> {
    let word = |s: &str| u32::from_str_radix(s, 16).ok().map(u32::to_ne_bytes);
    match s.len() {
        8 => Some(Ipv4Addr::from(word(s)?).to_string()),
        32 => {
            let mut bytes = [0; 16];
            for (i, b) in bytes.chunks_mut(4).enumerate() {
                b.copy_from_slice(&word(s.get(i * 8..i * 8 + 8)?)?);
            }
            Some(Ipv6Addr::from(bytes).to_canonical().to_string())
        }
        _ => None,
    }
}
pub fn ports() -> Vec<Port> {
    let mut ports = Vec::new();
    let mut sockets = HashMap::new();
    for proto in ["tcp", "tcp6", "udp", "udp6"] {
        for line in fs::read_to_string(format!("/proc/net/{proto}"))
            .unwrap_or_default()
            .lines()
        {
            let f: Vec<_> = line.split_whitespace().collect();
            if f.len() < 10 || f[3] != if proto.starts_with('t') { "0A" } else { "07" } {
                continue;
            }
            let Some((a, b)) = f[1].split_once(':') else {
                continue;
            };
            let (Some(address), Ok(port)) = (address(a), u16::from_str_radix(b, 16)) else {
                continue;
            };
            sockets.insert(PathBuf::from(format!("socket:[{}]", f[9])), ports.len());
            ports.push(Port {
                protocol: proto[..3].to_uppercase(),
                address,
                port,
                pid: 0,
                process: String::new(),
            });
        }
    }
    for d in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = d.file_name().to_string_lossy().parse() else {
            continue;
        };
        for fd in fs::read_dir(d.path().join("fd"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Ok(link) = fs::read_link(fd.path()) {
                if let Some(&i) = sockets.get(&link) {
                    ports[i].pid = pid;
                    ports[i].process = fs::read_to_string(d.path().join("comm"))
                        .unwrap_or_default()
                        .trim()
                        .to_owned();
                }
            }
        }
    }
    ports
}
