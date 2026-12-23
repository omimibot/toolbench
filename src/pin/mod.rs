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
    let w = u32::from_be_bytes(data[16..20].try_into().expect("four-byte IHDR width"));
    let h = u32::from_be_bytes(data[20..24].try_into().expect("four-byte IHDR height"));
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 25_000_000 {
        return Err(invalid());
    }
    #[cfg(windows)]
    return windows::show(&data, opacity, title);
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
            ])
            .stdin(Stdio::piped())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("missing pin input pipe"))
            .and_then(|mut pipe| pipe.write_all(&data));
        if !child.wait()?.success() {
            return Err(std::io::Error::other("pin window failed"));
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
        if ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .all(|k| env::var_os(k).is_none_or(|s| s.is_empty()))
        {
            return (false, "No desktop display. Try browser Picture-in-Picture.");
        }
        if !crate::cli::tkinter("import tkinter as t; w=t.Tk(); w.withdraw(); w.destroy()") {
            return (false, "Python 3, Tk and a working display are required.");
        }
        (true, "Native pin available via Python Tk")
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    (
        false,
        "Try Document Picture-in-Picture in a supporting browser.",
    )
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
    if !(20..=100).contains(&opacity) {
        return Err("invalid controlled pin path or opacity".into());
    }
    let (ok, msg) = capabilities();
    if !ok {
        return Err(msg.into());
    }
    let dir = stage(m)?;
    let mut child = Command::new(env::current_exe().map_err(err)?)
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
    let m = image::RgbaImage::from_raw(1, 2, vec![1, 2, 3, 255, 0, 0, 0, 0]).unwrap();
    assert_eq!(dib(&m), [3, 2, 1, 0, 255, 255, 255, 0]);
    let dir = stage(&m).unwrap();
    let p = dir.path().join("image.png");
    assert!(p.exists());
    assert!(window(&p, 19, "").is_err());
    drop(dir);
    assert!(!p.exists());
    assert!(window(&p, 100, "").is_err());
    assert!(!capabilities().1.is_empty())
}
