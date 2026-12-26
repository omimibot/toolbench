use crate::convert::{self, err, Result};
use std::{env, io::Read, path::Path, process::Command};
pub fn window(path: &Path, opacity: i64, title: &str) -> std::io::Result<()> {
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
    #[cfg(windows)]
    let file = windows::open(path)?;
    #[cfg(not(windows))]
    let file = {
        let before = path.symlink_metadata()?;
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path)?;
        let now = file.metadata()?;
        if !now.is_file() || !before.is_file() {
            return Err(invalid());
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            if now.dev() != before.dev()
                || now.ino() != before.ino()
                || now.nlink() != 1
                || now.uid() != dir.symlink_metadata()?.uid()
            {
                return Err(invalid());
            }
        }
        file
    };
    let mut data = vec![];
    file.take((16 << 20) + 1).read_to_end(&mut data)?;
    if data.len() > 16 << 20
        || data.len() < 33
        || !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
    {
        return Err(invalid());
    }
    let w = u32::from_be_bytes(data[16..20].try_into().expect("four-byte IHDR width"));
    let h = u32::from_be_bytes(data[20..24].try_into().expect("four-byte IHDR height"));
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 25_000_000 {
        return Err(invalid());
    }
    #[cfg(any(windows, target_os = "linux"))]
    let zoom = env::var("TOOLBENCH_PIN_ZOOM")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(100)
        .clamp(25, 300);
    #[cfg(windows)]
    return windows::show(&data, opacity, title, zoom);
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new("python3")
            .args([
                "-I",
                "-c",
                include_str!("../pin.py"),
                &opacity.to_string(),
                title,
                &zoom.to_string(),
            ])
            .stdin(Stdio::piped())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("missing pin input pipe"))
            .and_then(|mut pipe| pipe.write_all(&data));
        if !child.wait()?.success() {
            let (ok, reason) = capabilities();
            return Err(std::io::Error::other(if ok {
                "Tk failed to open the pin image."
            } else {
                reason
            }));
        }
        sent
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = title;
        Err(std::io::Error::other(capabilities().1))
    }
}
#[cfg(windows)]
mod windows;
pub fn capabilities() -> (bool, &'static str) {
    #[cfg(windows)]
    return (true, "Windows native pin available");
    #[cfg(target_os = "linux")]
    {
        linux_capabilities(
            ["DISPLAY", "WAYLAND_DISPLAY"]
                .iter()
                .any(|key| env::var_os(key).is_some_and(|v| !v.is_empty())),
            crate::cli::tkinter,
        )
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    (
        false,
        "Try Document Picture-in-Picture in a supporting browser.",
    )
}
#[cfg(target_os = "linux")]
fn linux_capabilities(display: bool, probe: impl Fn(&str) -> bool) -> (bool, &'static str) {
    if !display {
        return (
            false,
            "No DISPLAY or WAYLAND_DISPLAY. Start in a desktop session or use Picture-in-Picture.",
        );
    }
    if probe("import tkinter as t; w=t.Tk(); w.withdraw(); w.destroy()") {
        (true, "Native pin available via Python Tk")
    } else if !probe("import tkinter") {
        (
            false,
            "Install Python 3 and tkinter (python3-tk), then restart Toolbench.",
        )
    } else {
        (
            false,
            "Tk cannot connect. Check DISPLAY and XWayland or use Picture-in-Picture.",
        )
    }
}
#[cfg(target_os = "linux")]
#[test]
fn desktop_diagnostics() {
    assert!(linux_capabilities(false, |_| panic!("no display"))
        .1
        .contains("DISPLAY"));
    assert!(linux_capabilities(true, |_| false).1.contains("python3-tk"));
    assert!(linux_capabilities(true, |s| s == "import tkinter")
        .1
        .contains("XWayland"));
    assert!(linux_capabilities(true, |_| true).0);
}
fn stage(m: &image::RgbaImage) -> Result<tempfile::TempDir> {
    let b = convert::encode(m, "png", 100)?;
    if b.len() > convert::MAX {
        return Err("pin PNG exceeds 16 MiB".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("toolbench-pin-")
        .tempdir()
        .map_err(err)?;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write;
    options
        .open(dir.path().join("image.png"))
        .and_then(|mut f| f.write_all(&b))
        .map_err(err)?;
    Ok(dir)
}
pub fn launch(m: &image::RgbaImage, opacity: i64, title: &str) -> Result<()> {
    launch_zoomed(m, opacity, title, 100)
}
pub(crate) fn launch_zoomed(
    m: &image::RgbaImage,
    opacity: i64,
    title: &str,
    zoom: i64,
) -> Result<()> {
    if !(25..=300).contains(&zoom) {
        return Err("pin zoom must be 25–300%".into());
    }
    if !(20..=100).contains(&opacity) {
        return Err("invalid controlled pin path or opacity".into());
    }
    let (ok, msg) = capabilities();
    if !ok {
        return Err(msg.into());
    }
    let dir = stage(m)?;
    let mut child = Command::new(env::current_exe().map_err(err)?)
        .env("TOOLBENCH_PIN_ZOOM", zoom.to_string())
        .arg("--pin-window")
        .arg(dir.path().join("image.png"))
        .args(["--pin-opacity", &opacity.to_string(), "--pin-title", title])
        .spawn()
        .map_err(err)?;
    std::thread::spawn(move || {
        let _ = child.wait();
        drop(dir)
    });
    Ok(())
}
pub fn dib(m: &image::RgbaImage) -> Vec<u8> {
    m.pixels()
        .flat_map(|p| {
            let over = |v: u8| 255 - (((255 - v) as u32 * p[3] as u32 + 127) / 255) as u8;
            [over(p[2]), over(p[1]), over(p[0]), 0]
        })
        .collect()
}
#[test]
fn lifecycle() {
    let m = image::RgbaImage::from_raw(1, 2, vec![1, 2, 3, 255, 0, 0, 0, 0])
        .expect("lifecycle fixture");
    assert_eq!(dib(&m), [3, 2, 1, 0, 255, 255, 255, 0]);
    let dir = stage(&m).expect("lifecycle fixture");
    let p = dir.path().join("image.png");
    assert!(p.exists());
    assert!(window(&p, 19, "").is_err());
    drop(dir);
    assert!(!p.exists());
    assert!(window(&p, 100, "").is_err());
    assert!(!capabilities().1.is_empty())
}
