use super::*;
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, SystemInformation::*, Threading::*},
};

pub(crate) fn rss(h: HANDLE) -> u64 {
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of_val(&c) as u32;
    // SAFETY: Callers keep the process handle live and c spans exactly size bytes.
    if unsafe { GetProcessMemoryInfo(h, &mut c, size) } == 0 {
        0
    } else {
        c.WorkingSetSize as u64
    }
}
fn processes() -> std::io::Result<Vec<(u32, String)>> {
    let mut result = vec![];
    // SAFETY: The checked snapshot stays open while the sized entry is filled, then closes once.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(h, &mut e);
        while ok != 0 {
            let end = e
                .szExeFile
                .iter()
                .position(|n| *n == 0)
                .unwrap_or(e.szExeFile.len());
            result.push((
                e.th32ProcessID,
                String::from_utf16_lossy(&e.szExeFile[..end]),
            ));
            ok = Process32NextW(h, &mut e)
        }
        let end = GetLastError();
        CloseHandle(h);
        if end != ERROR_NO_MORE_FILES {
            return Err(std::io::Error::from_raw_os_error(end as i32));
        }
    }
    Ok(result)
}
impl Ops for Native {
    fn snapshot(&self) -> Snapshot {
        let mut s = Snapshot {
            capabilities: json!({"can_trim_processes":true,"can_drop_caches":false,"privilege_note":"Trims working sets of accessible user processes via Windows EmptyWorkingSet; protected system services are skipped."}),
            ..Default::default()
        };
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: m is writable and dwLength describes the entire structure.
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            s.total_bytes = m.ullTotalPhys;
            s.available_bytes = m.ullAvailPhys;
            s.swap_total_bytes = m.ullTotalPageFile.saturating_sub(m.ullTotalPhys);
            s.swap_used_bytes = m
                .ullTotalPageFile
                .saturating_sub(m.ullAvailPageFile)
                .saturating_sub(m.ullTotalPhys.saturating_sub(m.ullAvailPhys));
        }
        for (pid, name) in processes().unwrap_or_default() {
            for query in [PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_QUERY_INFORMATION] {
                // SAFETY: OpenProcess validates the numeric PID and access mask. Null is checked below.
                let h = unsafe { OpenProcess(query | PROCESS_VM_READ, 0, pid) };
                if h.is_null() {
                    continue;
                }
                let rss_bytes = rss(h);
                // SAFETY: This loop owns the non-null process handle and has finished querying it.
                unsafe {
                    CloseHandle(h);
                }
                if rss_bytes > 0 {
                    s.top_processes.push(Process {
                        pid,
                        name,
                        rss_bytes,
                        percent: 0.,
                    })
                }
                break;
            }
        }
        s.finish()
    }
    fn trim_self(&self) -> Result<(), String> {
        // SAFETY: The current process pseudo-handle is valid and requires no close.
        if unsafe { EmptyWorkingSet(GetCurrentProcess()) } == 0 {
            return Err(format!(
                "Toolbench working-set trim failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(120))
    }
    fn trim(&self, exclude: &[String], dry: bool) -> (usize, usize, String) {
        let entries = match processes() {
            Ok(v) => v,
            Err(e) => return (0, 0, format!("process enumeration failed: {e}")),
        };
        let (mut trimmed, mut skipped, mut inaccessible, mut failed) = (0, 0, 0, 0);
        for (pid, name) in entries {
            if pid == 0
                || pid == 4
                || pid == std::process::id()
                || exclude
                    .iter()
                    .any(|s| s.trim().to_lowercase() == name.to_lowercase())
            {
                skipped += 1;
                continue;
            }
            // SAFETY: Only successful opens are used and each handle is closed once after trimming.
            unsafe {
                let h = OpenProcess(
                    PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    pid,
                );
                if h.is_null() {
                    inaccessible += 1;
                    skipped += 1;
                    continue;
                }
                if dry || EmptyWorkingSet(h) != 0 {
                    trimmed += 1
                } else {
                    failed += 1;
                    skipped += 1
                }
                CloseHandle(h);
            }
        }
        (
            trimmed,
            skipped,
            if dry {
                format!("dry run: {trimmed} accessible user processes eligible for working-set trim ({skipped} skipped, including {inaccessible} inaccessible)")
            } else if failed + inaccessible > 0 {
                format!("Working-set trim: {inaccessible} processes inaccessible or exited, {failed} EmptyWorkingSet failures.")
            } else {
                String::new()
            },
        )
    }
}
