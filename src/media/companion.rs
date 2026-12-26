use super::*;
use std::{env, process::Stdio};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};
const FAILED: &str = "companion process or pipe failed";
fn find(name: &str) -> Option<PathBuf> {
    let cwd = env::current_dir().ok()?.canonicalize().ok()?;
    for dir in env::split_paths(&env::var_os("PATH")?) {
        let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        if !path.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !path
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                continue;
            }
        }
        if !path.is_absolute() || !dir.canonicalize().is_ok_and(|d| d != cwd) {
            continue;
        }
        return Some(path);
    }
    None
}
#[cfg(unix)]
struct Tree(i32);
#[cfg(unix)]
impl Tree {
    fn attach(child: &tokio::process::Child) -> Result<Self> {
        Ok(Self(child.id().ok_or(FAILED)? as i32))
    }
}
#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: The child PID is the positive ID of its isolated process group.
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
        }
    }
}
#[cfg(windows)]
struct Tree {
    _handle: std::os::windows::io::OwnedHandle,
}
#[cfg(windows)]
impl Tree {
    fn attach(child: &tokio::process::Child) -> Result<Self> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // Closing the last handle terminates the companion and its descendants.
        // SAFETY: The checked job handle is owned once, the zeroed limits are sized
        // for the requested class and the borrowed child handle remains live.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(FAILED);
            }
            let tree = Self {
                _handle: std::os::windows::io::OwnedHandle::from_raw_handle(handle),
            };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.raw_handle().ok_or(FAILED)?) == 0
            {
                return Err(FAILED);
            }
            resume(child.id().ok_or(FAILED)?)?;
            Ok(tree)
        }
    }
}

// std::process closes the primary thread handle after CreateProcess.
// The suspended companion has a single thread until we resume it.
#[cfg(windows)]
fn resume(pid: u32) -> Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{Diagnostics::ToolHelp::*, Threading::*},
    };
    // SAFETY: Checked handles transfer once to OwnedHandle. The zeroed thread
    // entry has its size set before the snapshot functions write to it.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(FAILED);
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut thread: THREADENTRY32 = std::mem::zeroed();
        thread.dwSize = std::mem::size_of_val(&thread) as u32;
        let mut found = Thread32First(snapshot.as_raw_handle(), &mut thread);
        while found != 0 {
            if thread.th32OwnerProcessID == pid {
                let handle = OpenThread(THREAD_SUSPEND_RESUME, 0, thread.th32ThreadID);
                if handle.is_null() {
                    return Err(FAILED);
                }
                let handle = OwnedHandle::from_raw_handle(handle);
                return (ResumeThread(handle.as_raw_handle()) == 1)
                    .then_some(())
                    .ok_or(FAILED);
            }
            found = Thread32Next(snapshot.as_raw_handle(), &mut thread);
        }
    }
    Err(FAILED)
}
async fn read(
    mut pipe: impl AsyncRead + Unpin,
    max: usize,
    progress: Option<&AtomicUsize>,
) -> Result<Vec<u8>> {
    let mut out = vec![];
    let mut buf = vec![0; 8192];
    loop {
        let n = pipe.read(&mut buf).await.map_err(|_| FAILED)?;
        if n == 0 {
            return Ok(out);
        }
        if let Some(p) = progress {
            for &b in &buf[..n] {
                if b == b'\n' {
                    if let Some(v) = std::str::from_utf8(&out)
                        .ok()
                        .and_then(|s| s.strip_prefix("tb:"))
                        .and_then(|s| s.trim().trim_end_matches('%').parse::<f64>().ok())
                        .filter(|n| (0.0..=100.0).contains(n))
                    {
                        p.store(v as usize, Ordering::Relaxed)
                    }
                    out.clear()
                } else if out.len() < 128 {
                    out.push(b)
                }
            }
        } else {
            if n + out.len() > max {
                return Err("companion output exceeded limit");
            }
            out.extend_from_slice(&buf[..n]);
        }
    }
}
pub(super) async fn run(
    path: &Path,
    args: &[&str],
    dir: Option<&Path>,
    max: usize,
    progress: Option<&AtomicUsize>,
    cancel: &CancellationToken,
    limit: Duration,
) -> Result<Vec<u8>> {
    if cancel.is_cancelled() {
        return Err("canceled");
    }
    let mut cmd = Command::new(path);
    cmd.args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if progress.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    for (k, _) in env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().ends_with("PROXY") {
            cmd.env_remove(k);
        }
    }
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_SUSPENDED);
    let mut child = cmd
        .spawn()
        .map_err(|_| "cannot launch companion, check executable permissions")?;
    let tree = match Tree::attach(&child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(e);
        }
    };
    let collect = async {
        let stdout = child.stdout.take().ok_or(FAILED)?;
        let stderr = child.stderr.take();
        let (out, _, status) = tokio::try_join!(
            read(stdout, max, progress),
            async {
                if let Some(pipe) = stderr {
                    read(pipe, 0, progress).await?;
                }
                Ok(())
            },
            async { child.wait().await.map_err(|_| FAILED) }
        )?;
        if !status.success() {
            return Err("companion exited unsuccessfully");
        }
        Ok(out)
    };
    let result = tokio::select! {
        biased;
        _=cancel.cancelled()=>Err("canceled"),
        r=timeout(limit,collect)=>r.unwrap_or(Err("companion timed out")),
    };
    // Stop descendants holding pipes before waiting for the direct child.
    drop(tree);
    if result.is_err() {
        let _ = child.start_kill();
        child.wait().await.map_err(|_| FAILED)?;
    }
    result
}
#[derive(Serialize, Default)]
pub(super) struct Tool {
    pub path: PathBuf,
    version: String,
    pub available: bool,
    diagnostic: &'static str,
}
pub(super) async fn discover(name: &str) -> Tool {
    let Some(path) = find(name) else {
        return Tool {
            diagnostic:
                "Install on an absolute PATH outside the current directory and restart Toolbench.",
            ..Tool::default()
        };
    };
    let args: &[&str] = if name == "ffmpeg" {
        &["-version"]
    } else {
        &["--ignore-config", "--no-plugin-dirs", "--version"]
    };
    let (version, diagnostic) = match run(
        &path,
        args,
        None,
        64 << 10,
        None,
        &CancellationToken::new(),
        Duration::from_secs(3),
    )
    .await
    {
        Ok(b) => {
            let first = String::from_utf8_lossy(&b)
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(256)
                .collect::<String>();
            if first.is_empty()
                || (name == "ffmpeg" && !first.starts_with("ffmpeg version "))
                || (name == "yt-dlp" && !first.starts_with(|c: char| c.is_ascii_digit()))
            {
                (
                    String::new(),
                    "Unexpected version output. Check the executable on PATH.",
                )
            } else {
                (first, "")
            }
        }
        Err(e) => (String::new(), e),
    };
    Tool {
        path,
        available: !version.is_empty(),
        version,
        diagnostic,
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Format {
    format_id: String,
    ext: String,
    vcodec: String,
    acodec: String,
    height: i64,
    format_note: String,
    has_drm: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Subtitle {
    ext: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Info {
    title: String,
    uploader: String,
    duration: f64,
    extractor: String,
    thumbnail: String,
    formats: Option<Vec<Format>>,
    subtitles: Option<std::collections::HashMap<String, Vec<Subtitle>>>,
    has_drm: bool,
    availability: String,
}
fn strip_nulls(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|_, v| !v.is_null());
            for v in o.values_mut() {
                strip_nulls(v)
            }
        }
        Value::Array(a) => a.iter_mut().for_each(strip_nulls),
        _ => (),
    }
}
pub async fn probe(raw: &str) -> Result<Value> {
    safehttp::validate(raw).await?;
    let path = find("yt-dlp").ok_or("yt-dlp unavailable")?;
    let b = run(
        &path,
        &[
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-playlist",
            "--skip-download",
            "--dump-single-json",
            "--no-warnings",
            "--",
            raw,
        ],
        None,
        4 << 20,
        None,
        &CancellationToken::new(),
        Duration::from_secs(30),
    )
    .await?;
    let bad = "invalid or restricted media";
    let mut v: Value = serde_json::from_slice(&b).map_err(|_| bad)?;
    strip_nulls(&mut v);
    let mut i: Info = serde_json::from_value(v).map_err(|_| bad)?;
    if i.has_drm || !matches!(&*i.availability, "" | "public" | "unlisted") {
        return Err(bad);
    }
    if let Some(f) = &mut i.formats {
        if !f.is_empty() {
            f.retain(|v| !v.has_drm);
            if f.is_empty() {
                return Err("DRM media is unsupported");
            }
        }
    }
    Ok(json!(i))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_terminates_descendants() {
        let dir = tempfile::tempdir().expect("create test directory");
        let script = "(sleep 0.5; echo leaked > marker) & echo ready > started; wait";
        let args = ["-c", script];
        let cancel = CancellationToken::new();
        let task = run(
            Path::new("/bin/sh"),
            &args,
            Some(dir.path()),
            1024,
            None,
            &cancel,
            Duration::from_secs(5),
        );
        {
            tokio::pin!(task);
            tokio::select! {
                _ = &mut task => panic!("companion exited before cancellation"),
                _ = async {
                    while !dir.path().join("started").exists() {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                } => {}
            }
            cancel.cancel();
            assert_eq!(task.await, Err("canceled"));
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(!dir.path().join("marker").exists());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn timeout_reaps_child() {
        let dir = tempfile::tempdir().expect("create test directory");
        let result = run(
            Path::new("/bin/sh"),
            &["-c", "echo $$ > pid; exec sleep 30"],
            Some(dir.path()),
            64,
            None,
            &CancellationToken::new(),
            Duration::from_millis(500),
        )
        .await;
        assert_eq!(result, Err("companion timed out"));
        let pid = fs::read_to_string(dir.path().join("pid")).expect("timeout reaps child fixture");
        assert!(!Path::new("/proc").join(pid.trim()).exists());
    }
    #[tokio::test]
    async fn partial_output_removed_on_failure_or_cancel() {
        use std::os::unix::fs::PermissionsExt;
        for cancel in [false, true] {
            let d = tempfile::tempdir().expect("create test directory");
            let script = d.path().join("ffmpeg");
            let end = if cancel { "exec sleep 30" } else { "exit 1" };
            fs::write(
                &script,
                format!("#!/bin/sh\necho partial > media.wav\n{end}\n"),
            )
            .expect("partial output removed on failure or cancel fixture");
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700))
                .expect("partial output removed on failure or cancel fixture");
            let output = d.path().join("out");
            let mgr = Manager::new(output.clone());
            assert!(mgr
                .tools
                .set((
                    Tool::default(),
                    Tool {
                        path: script,
                        available: true,
                        ..Tool::default()
                    }
                ))
                .is_ok());
            let input = d.path().join("input.wav");
            fs::write(&input, "test").expect("partial output removed on failure or cancel fixture");
            let job = mgr
                .transcode(
                    serde_json::from_value(json!({"input":input,"preset":"audio-wav"}))
                        .expect("partial output removed on failure or cancel fixture"),
                )
                .await
                .expect("async test operation");
            let id = job["id"].as_str().expect("expected string");
            let stage = output.join(".staging").join(id);
            timeout(Duration::from_secs(5), async {
                if cancel {
                    while !stage.join("media.wav").exists() {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    mgr.cancel(id)
                        .expect("partial output removed on failure or cancel fixture");
                }
                while mgr.jobs()[0].active() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("async test operation");
            mgr.close().await;
            assert_eq!(
                mgr.jobs()[0].state,
                if cancel { "canceled" } else { "failed" }
            );
            assert!(!stage.exists());
            assert!(!output.join(format!("{id}.wav")).exists());
        }
    }
}
