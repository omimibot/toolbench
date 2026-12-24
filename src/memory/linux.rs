use super::*;
use std::collections::HashMap;

fn meminfo(raw: &str) -> Snapshot {
    let vals: HashMap<_, _> = raw
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let mut f = v.split_whitespace();
            let n = f.next()?.parse::<u64>().ok()?;
            Some((
                k.trim(),
                n.checked_mul(if f.next().is_some_and(|u| u.eq_ignore_ascii_case("kb")) {
                    1024
                } else {
                    1
                })?,
            ))
        })
        .collect();
    let get = |k: &str| vals.get(k).copied().unwrap_or_default();
    let total = get("MemTotal");
    let fallback = ["MemFree", "Buffers", "Cached", "SReclaimable"]
        .map(get)
        .into_iter()
        .fold(0, u64::saturating_add)
        .min(total);
    Snapshot {
        total_bytes: total,
        available_bytes: vals.get("MemAvailable").copied().unwrap_or(fallback),
        free_bytes: get("MemFree"),
        buffers_bytes: get("Buffers"),
        cached_bytes: get("Cached"),
        reclaimable_bytes: get("SReclaimable"),
        swap_total_bytes: get("SwapTotal"),
        swap_used_bytes: get("SwapTotal").saturating_sub(get("SwapFree")),
        ..Default::default()
    }
}
fn psi(raw: &str) -> (f64, f64) {
    let avg = |key: &str| {
        raw.lines()
            .find_map(|l| {
                let mut fields = l.split_whitespace();
                if fields.next() != Some(key) {
                    return None;
                }
                fields.find_map(|v| v.strip_prefix("avg10=")?.parse().ok())
            })
            .unwrap_or(0.)
    };
    (avg("some"), avg("full"))
}
fn process(entry: fs::DirEntry) -> Option<Process> {
    let pid = entry.file_name().to_str()?.parse().ok()?;
    let data = fs::read(entry.path().join("status")).ok()?;
    let text = String::from_utf8_lossy(&data);
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    let rss_bytes = field("VmRSS:")?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)?;
    (rss_bytes > 0).then(|| Process {
        pid,
        name: field("Name:").unwrap_or_default().into(),
        rss_bytes,
        percent: 0.,
    })
}
const DROP: &str = "/proc/sys/vm/drop_caches";
const ADVICE: &str = "Cache drop needs root and writable /proc/sys/vm/drop_caches. Leave drop_caches disabled for unprivileged cleanup.";

fn cache_control() -> std::io::Result<fs::File> {
    // SAFETY: geteuid takes no arguments and returns the effective UID.
    if unsafe { libc::geteuid() } != 0 {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    fs::OpenOptions::new().write(true).open(DROP)
}
impl Ops for Native {
    fn snapshot(&self) -> Snapshot {
        let mut s = meminfo(&fs::read_to_string("/proc/meminfo").unwrap_or_default());
        (s.psi_some_avg10, s.psi_full_avg10) =
            psi(&fs::read_to_string("/proc/pressure/memory").unwrap_or_default());
        s.top_processes = fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(process)
            .collect();
        let drop = cache_control().is_ok();
        s.capabilities = json!({"can_trim_processes":false,"can_drop_caches":drop});
        if !drop {
            s.capabilities["privilege_note"] = json!(ADVICE)
        }
        s.finish()
    }
    fn trim_self(&self) -> Result<(), String> {
        #[cfg(target_env = "gnu")]
        // SAFETY: glibc accepts zero padding and manages its own allocator locks.
        unsafe {
            libc::malloc_trim(0);
        }
        Ok(())
    }
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(120))
    }
    fn drop_caches(&self, level: i64, dry: bool) -> (bool, String) {
        use std::io::Write;
        let mut control = match cache_control() {
            Ok(file) => file,
            Err(e) => {
                let mode = if dry {
                    "dry run: unavailable"
                } else {
                    "skipped"
                };
                return (false, format!("Cache drop {mode} ({e}). {ADVICE}"));
            }
        };
        if dry {
            return (
                false,
                format!("dry run: would sync and write {level} to {DROP}"),
            );
        }
        // SAFETY: sync takes no pointers and has no caller preconditions.
        unsafe { libc::sync() }
        match control.write_all(format!("{level}\n").as_bytes()) {
            Ok(()) => (true, String::new()),
            Err(e) => (false, format!("Cache drop failed ({e}). {ADVICE}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meminfo_and_swap() {
        let s=meminfo("MemTotal: 100 kB\nMemAvailable: 36 KB\nMemFree: 8 kB\nSwapTotal: 20 kB\nSwapFree: 12 kB\nBad: nan").finish();
        assert_eq!(s.used_percent, 64.);
        assert_eq!(s.free_bytes, 8192);
        assert_eq!(s.swap_used_bytes, 8192);
    }
    #[test]
    fn fallback_clamps_and_handles_missing_values() {
        let data = "MemTotal: 100\nMemFree: 20\nBuffers: 4\nCached: 10\nSReclaimable: 6";
        assert_eq!(meminfo(data).available_bytes, 40);
        assert_eq!(
            meminfo(&format!("{data}\nCached: 256")).available_bytes,
            100
        );
        assert!(meminfo("").finish().host_metrics_unknown)
    }
    #[test]
    fn pressure_uses_only_avg10() {
        assert_eq!(
            psi("some avg60=3 avg10=4.25 total=33\nfull avg10=1.1\nother avg10=5"),
            (4.25, 1.1)
        );
        assert_eq!(psi("some avg10=?"), (0., 0.));
    }
}
