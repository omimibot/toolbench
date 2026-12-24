use super::*;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tokio::io::AsyncWriteExt;
const BAD: &str = "unsafe or changed file path";
pub fn safe(n: &str) -> bool {
    if n.is_empty()
        || n.len() > 255
        || n.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || n.ends_with(['.', ' '])
        || n.chars().any(char::is_control)
    {
        return false;
    }
    let upper = n.to_uppercase();
    let base = upper
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    !matches!(base, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|s| s.chars().count() == 1 && "123456789¹²³".contains(s))
}
pub fn filename(h: &hyper::HeaderMap) -> Option<String> {
    if h.get_all("x-file-name").iter().count() != 1 {
        return None;
    }
    let s = h.get("x-file-name")?.to_str().ok()?.replace('+', " ");
    for (i, c) in s.bytes().enumerate() {
        if c == 37
            && !s
                .as_bytes()
                .get(i + 1..i + 3)
                .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
        {
            return None;
        }
    }
    let n = percent_encoding::percent_decode_str(&s)
        .decode_utf8()
        .ok()?
        .into_owned();
    safe(&n).then_some(n)
}
fn clean(p: &Path) -> bool {
    p.is_absolute()
        && p.components().collect::<PathBuf>().as_os_str() == p.as_os_str()
        && p.components().all(|c| match c {
            std::path::Component::RootDir => true,
            std::path::Component::Prefix(v) => matches!(v.kind(), std::path::Prefix::Disk(_)),
            std::path::Component::Normal(n) => n.to_str().is_some_and(safe),
            _ => false,
        })
}
fn checked(p: &Path) -> Result<Metadata> {
    let m = p.symlink_metadata().map_err(err)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(BAD.into());
        }
    }
    if !m.is_dir() && !m.is_file() {
        return Err(BAD.into());
    }
    Ok(m)
}
pub(crate) fn check(p: &Path) -> Result<()> {
    for a in p.ancestors() {
        checked(a)?;
    }
    Ok(())
}
pub fn inbox(dir: &str, id: &str) -> Result<PathBuf> {
    let p = Path::new(dir);
    if !clean(p) {
        return Err("choose an absolute inbox directory".into());
    }
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    let mut cur = PathBuf::new();
    for c in p.components() {
        cur.push(c);
        if matches!(c, std::path::Component::Normal(_)) {
            if !cur.try_exists().map_err(err)? {
                builder.create(&cur).map_err(err)?
            }
            checked(&cur)?;
        }
    }
    let dest = p.join(format!("session-{id}"));
    builder.create(&dest).map_err(err)?;
    Ok(dest)
}
#[cfg(windows)]
pub(crate) fn identity(f: &File) -> Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: f owns the handle throughout the call and info is writable.
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return Err(BAD.into());
    }
    Ok((
        info.dwVolumeSerialNumber as u64,
        (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
    ))
}
#[cfg(unix)]
pub(crate) fn identity(f: &File) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata().map_err(err)?;
    Ok((m.dev(), m.ino()))
}
fn contained(p: &Path, root: &Path) -> Result<PathBuf> {
    check(p)?;
    let canonical = p.canonicalize().map_err(err)?;
    if !canonical.starts_with(root) {
        return Err(BAD.into());
    }
    Ok(canonical)
}
pub(crate) fn open(p: &Path, root: &Path) -> Result<File> {
    let canonical = contained(p, root)?;
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x200000);
    }
    let file = opts.open(p).map_err(err)?;
    // Check the opened handle too: an ancestor can change during open.
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let actual = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).map_err(err)?;
        if actual != canonical {
            return Err(BAD.into());
        }
    }
    #[cfg(windows)]
    {
        use same_file::Handle;
        if Handle::from_file(file.try_clone().map_err(err)?).map_err(err)?
            != Handle::from_path(&canonical).map_err(err)?
        {
            return Err(BAD.into());
        }
    }
    if contained(p, root)? != canonical {
        return Err(BAD.into());
    }
    Ok(file)
}
pub struct Entry {
    path: PathBuf,
    root: Arc<PathBuf>,
    name: String,
    pub size: u64,
    pub modified: std::time::SystemTime,
    id: Option<(u64, u64)>,
    #[cfg(target_os = "linux")]
    changed: (i64, i64),
}
#[cfg(target_os = "linux")]
fn changed(m: &Metadata) -> (i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (m.ctime(), m.ctime_nsec())
}
impl Entry {
    pub fn open(&self) -> Result<File> {
        let f = open(&self.path, &self.root)?;
        let m = f.metadata().map_err(err)?;
        #[cfg(target_os = "linux")]
        if changed(&m) != self.changed {
            return Err(BAD.into());
        }
        if !m.is_file()
            || Some(identity(&f)?) != self.id
            || m.len() != self.size
            || m.modified().ok() != Some(self.modified)
        {
            return Err(BAD.into());
        }
        Ok(f)
    }
}
pub struct Item {
    pub info: Value,
    pub entries: Vec<Entry>,
    pub folder: bool,
    digest: std::sync::OnceLock<String>,
}
impl Item {
    pub fn snapshot(path: &Path) -> Result<Self> {
        if !clean(path) {
            return Err(BAD.into());
        }
        check(path)?;
        let root = Arc::new(path.canonicalize().map_err(err)?);
        let name = path.file_name().and_then(|v| v.to_str()).ok_or(BAD)?;
        let folder = checked(path)?.is_dir();
        let mut entries = vec![];
        let mut total = 0u64;
        let mut stack = vec![path.to_owned()];
        while let Some(p) = stack.pop() {
            let m = checked(&p)?;
            if !p.file_name().and_then(|v| v.to_str()).is_some_and(safe) {
                return Err(BAD.into());
            }
            let mut rel = p
                .strip_prefix(path)
                .map_err(err)?
                .to_str()
                .ok_or(BAD)?
                .replace('\\', "/");
            let (id, size, modified) = if m.is_dir() {
                contained(&p, &root)?;
                let mut children = fs::read_dir(&p)
                    .map_err(err)?
                    .map(|v| v.map(|e| e.path()))
                    .collect::<io::Result<Vec<_>>>()
                    .map_err(err)?;
                children.sort();
                stack.extend(children.into_iter().rev());
                if p == path {
                    continue;
                }
                rel.push('/');
                (None, 0, m.modified().map_err(err)?)
            } else {
                let f = open(&p, &root)?;
                let meta = f.metadata().map_err(err)?;
                if !meta.is_file() {
                    return Err(BAD.into());
                }
                total = total.checked_add(meta.len()).ok_or(BAD)?;
                (
                    Some(identity(&f)?),
                    meta.len(),
                    meta.modified().map_err(err)?,
                )
            };
            entries.push(Entry {
                #[cfg(target_os = "linux")]
                changed: changed(&m),
                path: p,
                root: root.clone(),
                name: rel,
                id,
                size,
                modified,
            });
        }
        Ok(Self {
            folder,
            digest: Default::default(),
            info: json!({"Name":name,"ID":random(16)?,"Folder":folder,"Bytes":total}),
            entries,
        })
    }
    pub fn info(&self) -> Value {
        let mut info = self.info.clone();
        if let Some(hash) = self.digest.get() {
            info["SHA256"] = json!(hash);
        }
        info
    }
    // Hash on first access, off the async runtime. Subsequent ranges still
    // recheck the snapshot, but do not reread the entire file.
    pub fn download(&self, stop: &CancellationToken) -> Result<(File, String)> {
        let entry = self.entries.first().ok_or(BAD)?;
        let mut file = entry.open()?;
        if let Some(hash) = self.digest.get() {
            return Ok((file, hash.clone()));
        }
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = [0; 65536];
        let mut input = (&mut file).take(entry.size);
        while input.limit() > 0 {
            if stop.is_cancelled() {
                return Err(BAD.into());
            }
            let n = input.read(&mut buf).map_err(err)?;
            if n == 0 {
                return Err(BAD.into());
            }
            hash.update(&buf[..n]);
        }
        let file = entry.open()?;
        let digest = data_encoding::HEXLOWER.encode(hash.finish().as_ref());
        if self.digest.get_or_init(|| digest.clone()) != &digest {
            return Err(BAD.into());
        }
        Ok((file, digest))
    }
    pub fn archive(&self, out: impl Write) -> io::Result<()> {
        let mut z = zip::ZipWriter::new_stream(out);
        for e in &self.entries {
            let mut options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(e.size >= u32::MAX as u64);
            // ZIP timestamps cannot represent pre-1980 or far-future dates.
            let modified = e
                .modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_secs()).ok())
                .and_then(|s| time::OffsetDateTime::from_unix_timestamp(s).ok());
            if let Some(dt) = modified.and_then(|t| {
                zip::DateTime::from_date_and_time(
                    t.year() as _,
                    t.month() as _,
                    t.day(),
                    t.hour(),
                    t.minute(),
                    t.second(),
                )
                .ok()
            }) {
                options = options.last_modified_time(dt)
            }
            if e.id.is_none() {
                z.add_directory(&e.name, options)?;
                continue;
            }
            let f = e.open().map_err(io::Error::other)?;
            z.start_file(&e.name, options)?;
            if io::copy(&mut f.take(e.size), &mut z)? != e.size {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        z.finish()?;
        Ok(())
    }
}
pub async fn save(
    dir: &Path,
    mut body: Incoming,
    limit: u64,
    n: &mut u64,
) -> std::result::Result<tempfile::TempPath, u16> {
    check(dir).map_err(|_| 400u16)?;
    let root = dir.canonicalize().map_err(|_| 400u16)?;
    let (f, path) = tempfile::Builder::new()
        .prefix(&format!("{}-", random(16).map_err(|_| 500u16)?))
        .tempfile_in(dir)
        .map_err(|_| 400u16)?
        .into_parts();
    let verify = || {
        let current = open(&path, &root).map_err(|_| 400u16)?;
        identity(&current).map_err(|_| 400u16)
    };
    let id = identity(&f).map_err(|_| 400u16)?;
    if verify()? != id {
        return Err(400);
    }
    let mut file = tokio::fs::File::from_std(f);
    while let Some(frame) = body.frame().await {
        if let Ok(b) = frame.map_err(|_| 400u16)?.into_data() {
            let take = (b.len() as u64).min(limit.saturating_sub(*n)) as usize;
            file.write_all(&b[..take]).await.map_err(|_| 400u16)?;
            *n += take as u64;
            if take < b.len() {
                return Err(413);
            }
        }
    }
    file.flush().await.map_err(|_| 400u16)?;
    if verify()? != id {
        return Err(400);
    }
    drop(file);
    Ok(path)
}
#[test]
fn names() {
    for n in [
        "",
        "..",
        "x/../a",
        "\\\\unc",
        "a:b",
        "NUL",
        "cOm¹.txt",
        "prn .log",
        "LPT2",
        "space ",
        "trailing.",
    ] {
        assert!(!safe(n))
    }
    assert!(safe("image.png"))
}

#[cfg(target_os = "linux")]
#[test]
fn folder_rejects_traversal_and_swapped_ancestors() -> anyhow::Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("share");
    let nested = root.join("nested");
    fs::create_dir_all(&nested)?;
    fs::write(nested.join("text"), "abc")?;
    let folder = Item::snapshot(&root).map_err(io::Error::other)?;
    let mut buf = Vec::new();
    folder.archive(&mut buf)?;
    let mut zip = zip::ZipArchive::new(io::Cursor::new(buf))?;
    let mut text = String::new();
    zip.by_name("nested/text")?.read_to_string(&mut text)?;
    assert_eq!(text, "abc");
    let outside = tmp.path().join("outside");
    fs::rename(&nested, &outside)?;
    symlink(&outside, &nested)?;
    assert!(Item::snapshot(&root.join("../outside")).is_err());
    assert!(Item::snapshot(&root).is_err());
    assert!(folder.archive(io::sink()).is_err());
    Ok(())
}
