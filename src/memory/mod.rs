mod policy;
mod scheduler;
pub use policy::{CleanRequest, Policy};
pub use scheduler::Manager;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
pub(crate) mod windows;

struct Native;
trait Ops {
    fn snapshot(&self) -> Snapshot;
    fn trim_self(&self) -> Result<(), String> {
        Ok(())
    }
    fn trim(&self, _: &[String], _: bool) -> (usize, usize, String) {
        (0, 0, "working-set trim is Windows-only".into())
    }
    fn drop_caches(&self, _: i64, _: bool) -> (bool, String) {
        (false, "drop_caches is Linux-only".into())
    }
    fn temp_dir(&self) -> std::path::PathBuf {
        std::env::temp_dir()
    }
    fn settle(&self) {}
}
#[cfg(not(any(windows, target_os = "linux")))]
impl Ops for Native {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            capabilities: json!({
                "can_trim_processes": false, "can_drop_caches": false,
                "privilege_note": "Host RAM metrics are available on Linux and Windows."
            }),
            ..Default::default()
        }
        .finish()
    }
}

fn timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
fn percent(n: u64, total: u64) -> f64 {
    if total == 0 {
        0.
    } else {
        (1000. * n as f64 / total as f64).round() / 10.
    }
}
pub(crate) fn heap() -> (usize, usize, usize) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: glibc returns the allocator statistics by value.
        let m = unsafe { libc::mallinfo2() };
        (m.uordblks + m.hblkhd, m.arena, m.arena + m.hblkhd)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapSummary, HEAP_SUMMARY};
        let mut summary = HEAP_SUMMARY {
            cb: size_of::<HEAP_SUMMARY>() as u32,
            ..Default::default()
        };
        // SAFETY: The process heap stays live and summary has the required size field.
        if unsafe { HeapSummary(GetProcessHeap(), 0, &mut summary) } == 0 {
            return (0, 0, 0);
        }
        (summary.cbAllocated, summary.cbCommitted, summary.cbReserved)
    }
    #[cfg(not(any(windows, all(target_os = "linux", target_env = "gnu"))))]
    {
        (0, 0, 0)
    }
}
#[derive(Default, Serialize)]
struct Process {
    pid: u32,
    name: String,
    rss_bytes: u64,
    percent: f64,
}
fn zero(n: &f64) -> bool {
    *n == 0.
}
#[derive(Default, Serialize)]
struct Snapshot {
    timestamp: String,
    os: &'static str,
    total_bytes: u64,
    available_bytes: u64,
    used_bytes: u64,
    used_percent: f64,
    free_bytes: u64,
    cached_bytes: u64,
    buffers_bytes: u64,
    reclaimable_bytes: u64,
    swap_total_bytes: u64,
    swap_used_bytes: u64,
    #[serde(skip_serializing_if = "zero")]
    psi_some_avg10: f64,
    #[serde(skip_serializing_if = "zero")]
    psi_full_avg10: f64,
    process_rss_bytes: u64,
    process_heap_bytes: usize,
    process_heap_inuse: usize,
    process_sys_bytes: usize,
    top_processes: Vec<Process>,
    capabilities: Value,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    host_metrics_unknown: bool,
}
impl Snapshot {
    fn finish(mut self) -> Self {
        self.timestamp = timestamp();
        self.os = crate::platform::OS;
        self.process_rss_bytes = crate::platform::rss();
        (
            self.process_heap_bytes,
            self.process_heap_inuse,
            self.process_sys_bytes,
        ) = heap();
        self.host_metrics_unknown = self.total_bytes == 0;
        self.used_bytes = self.total_bytes.saturating_sub(self.available_bytes);
        self.used_percent = percent(self.used_bytes, self.total_bytes);
        self.top_processes
            .sort_by_key(|p| (std::cmp::Reverse(p.rss_bytes), p.pid));
        self.top_processes.truncate(15);
        for p in &mut self.top_processes {
            p.percent = percent(p.rss_bytes, self.total_bytes)
        }
        self.capabilities["can_clean_temp"] = json!(true);
        self.capabilities["temp_dir"] = json!(std::env::temp_dir());
        self
    }
}
pub fn telemetry() -> Value {
    json!(Native.snapshot())
}

#[cfg(unix)]
fn owned(_: &Path, m: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid takes no arguments and returns the real UID.
    m.uid() == unsafe { libc::getuid() }
}
#[cfg(windows)]
use crate::platform::owned;
fn clean_temp(dir: &Path, age: i64, dry: bool) -> (usize, u64, String) {
    if !dir.is_absolute()
        || dir.parent().is_none()
        || dir
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
    {
        return (0, 0, "temporary directory unavailable".into());
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => return (0, 0, format!("temp scan skipped: {e}")),
    };
    let cutoff = SystemTime::now() - Duration::from_secs(age as u64 * 60);
    let (mut count, mut bytes, mut skipped) = (0, 0, 0);
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(m) = path.symlink_metadata() else {
            continue;
        };
        if !m.is_file() || !m.modified().is_ok_and(|t| t <= cutoff) || !owned(&path, &m) {
            continue;
        }
        if dry || fs::remove_file(path).is_ok() {
            count += 1;
            bytes += m.len()
        } else {
            skipped += 1
        }
    }
    (
        count,
        bytes,
        if skipped > 0 {
            format!("skipped {skipped} busy or protected temp files")
        } else {
            String::new()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stale_regular_files_in_temp_root() {
        let temp = tempfile::tempdir().expect("create test directory");
        let dir = temp.path();
        let old = dir.join("old");
        let nested = dir.join("nested");
        fs::create_dir(&nested).expect("only stale regular files in temp root fixture");
        for path in [&old, &nested.join("other")] {
            fs::write(path, b"abc").expect("only stale regular files in temp root fixture");
            fs::File::options()
                .write(true)
                .open(path)
                .expect("only stale regular files in temp root fixture")
                .set_modified(SystemTime::UNIX_EPOCH)
                .expect("only stale regular files in temp root fixture");
        }
        fs::write(dir.join("fresh"), b"keep")
            .expect("only stale regular files in temp root fixture");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&old, dir.join("link"))
            .expect("only stale regular files in temp root fixture");
        assert_eq!(clean_temp(dir, 5, true), (1, 3, String::new()));
        assert!(old.exists());
        assert_eq!(clean_temp(dir, 5, false), (1, 3, String::new()));
        assert!(!old.exists());
        assert!(nested.join("other").exists() && dir.join("fresh").exists());
        #[cfg(unix)]
        assert!(dir.join("link").is_symlink());
    }
    #[test]
    fn top_process_ties_use_pid() {
        let s = Snapshot {
            total_bytes: 1000,
            top_processes: (1..=20)
                .rev()
                .map(|pid| Process {
                    pid,
                    rss_bytes: if pid == 20 { 123 } else { 100 },
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
        .finish();
        assert_eq!(s.top_processes.len(), 15);
        assert_eq!(s.top_processes[0].percent, 12.3);
        assert_eq!(s.top_processes[1].pid, 1);
    }
}
