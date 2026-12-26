mod companion;
mod transcode;
use crate::{
    lanshare::{check_path, file_id, open_file},
    safehttp,
};
pub use companion::probe;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};
use tokio::{sync::OnceCell, time::timeout};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
pub use transcode::Transcode;
type Result<T> = std::result::Result<T, &'static str>;
const FILE: &str = "file operation failed";
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Download {
    url: String,
    preset: String,
    subtitles: bool,
}
enum Task {
    Local(Transcode, fs::File),
    Remote(Download),
}
#[derive(Serialize)]
struct Job {
    id: String,
    preset: String,
    state: &'static str,
    #[serde(skip)]
    progress: Arc<AtomicUsize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    error: &'static str,
    #[serde(skip)]
    task: Option<Task>,
    #[serde(skip)]
    cancel: CancellationToken,
}
impl Job {
    fn view(&self) -> Value {
        let mut v = json!(self);
        v["progress"] = json!(self.progress.load(Ordering::Relaxed));
        v
    }
    fn active(&self) -> bool {
        matches!(self.state, "queued" | "running")
    }
    fn cancel(&mut self) {
        self.cancel.cancel();
        if self.state == "queued" {
            self.state = "canceled";
            self.task = None;
        }
    }
}
pub struct Manager {
    dir: PathBuf,
    jobs: Mutex<Vec<Job>>,
    tools: OnceCell<(companion::Tool, companion::Tool)>,
    tracker: TaskTracker,
}
fn format(p: &str) -> Result<&'static str> {
    Ok(match p {
        "best" => "bv*+ba/b",
        "1080p" => "bv*[height<=1080]+ba/b[height<=1080]",
        "720p" => "bv*[height<=720]+ba/b[height<=720]",
        "audio-mp3" | "audio-m4a" => "ba/b",
        "direct" => "",
        _ => return Err("invalid preset or subtitles"),
    })
}
impl Manager {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            dir,
            jobs: Mutex::default(),
            tools: OnceCell::new(),
            tracker: TaskTracker::new(),
        })
    }
    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }
    async fn tools(&self) -> &(companion::Tool, companion::Tool) {
        self.tools
            .get_or_init(|| async {
                tokio::join!(companion::discover("yt-dlp"), companion::discover("ffmpeg"))
            })
            .await
    }
    pub async fn status(&self) -> Value {
        let (yt, ff) = self.tools().await;
        let jobs = self.jobs().iter().rev().map(Job::view).collect::<Vec<_>>();
        json!({"yt_dlp":yt,"ffmpeg":ff,"directory":self.dir,"jobs":jobs})
    }
    pub async fn start(self: &Arc<Self>, q: Download) -> Result<Value> {
        format(&q.preset)?;
        if q.preset == "direct" && q.subtitles {
            return Err("invalid preset or subtitles");
        }
        safehttp::validate(&q.url).await?;
        if q.preset != "direct" {
            let (yt, ff) = self.tools().await;
            if !yt.available {
                return Err("yt-dlp unavailable");
            }
            if !ff.available && q.preset != "best" {
                return Err("preset requires ffmpeg");
            }
        }
        self.enqueue(q.preset.clone(), Task::Remote(q))
    }
    fn enqueue(self: &Arc<Self>, preset: String, task: Task) -> Result<Value> {
        let mut jobs = self.jobs();
        if self.tracker.is_closed() || jobs.iter().filter(|j| j.state == "queued").count() >= 10 {
            return Err("queue unavailable");
        }
        if jobs.len() >= 32 {
            let i = jobs
                .iter()
                .position(|j| !j.active())
                .ok_or("queue unavailable")?;
            jobs.remove(i);
        }
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| FILE)?;
        jobs.push(Job {
            id: data_encoding::HEXLOWER.encode(&id),
            preset,
            state: "queued",
            progress: Arc::default(),
            files: vec![],
            error: "",
            task: Some(task),
            cancel: CancellationToken::new(),
        });
        self.schedule(&mut jobs);
        Ok(jobs
            .last()
            .expect("scheduling preserves the appended job")
            .view())
    }
    fn schedule(self: &Arc<Self>, jobs: &mut [Job]) {
        let active = jobs.iter().filter(|j| j.state == "running").count();
        for job in jobs
            .iter_mut()
            .filter(|j| j.state == "queued")
            .take(2 - active)
        {
            job.state = "running";
            let (id, progress, cancel, task) = (
                job.id.clone(),
                job.progress.clone(),
                job.cancel.clone(),
                job.task.take().expect("queued jobs own their task"),
            );
            let mgr = self.clone();
            self.tracker.spawn(async move {
                let result = mgr.run(&id, task, &progress, &cancel).await;
                let mut jobs = mgr.jobs();
                let Some(job) = jobs.iter_mut().find(|j| j.id == id) else {
                    return;
                };
                match result {
                    Ok(mut publication) if !cancel.is_cancelled() => {
                        job.state = "done";
                        job.files = std::mem::take(&mut publication.files);
                        progress.store(100, Ordering::Relaxed);
                    }
                    Ok(publication) => {
                        drop(publication);
                        job.state = "canceled";
                    }
                    Err(_) if cancel.is_cancelled() => job.state = "canceled",
                    Err(e) => {
                        job.state = "failed";
                        job.error = e;
                    }
                }
                mgr.schedule(&mut jobs);
            });
        }
    }
    pub fn cancel(&self, id: &str) -> Result<Value> {
        self.jobs()
            .iter_mut()
            .find(|j| j.id == id && j.active())
            .ok_or("no active job with this ID")?
            .cancel();
        Ok(json!({}))
    }
    pub async fn close(&self) {
        {
            let mut jobs = self.jobs();
            self.tracker.close();
            for j in jobs.iter_mut() {
                j.cancel()
            }
        }
        self.tracker.wait().await;
    }
    async fn run(
        &self,
        id: &str,
        task: Task,
        progress: &AtomicUsize,
        cancel: &CancellationToken,
    ) -> Result<Publication> {
        if cancel.is_cancelled() {
            return Err("canceled");
        }
        let stage = self.dir.join(".staging");
        prepare(&stage)?;
        let root = directory(&self.dir)?;
        let stage_root = directory(&stage)?;
        if stage_root.parent() != Some(root.as_path()) {
            return Err(FILE);
        }
        let mut private = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            private.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = private
            .prefix(id)
            .rand_bytes(0)
            .tempdir_in(stage)
            .map_err(|_| FILE)?;
        let path = dir.path();
        if directory(path)? != stage_root.join(id) {
            return Err(FILE);
        }
        match task {
            Task::Local(q, input) => {
                q.run(&self.tools().await.1.path, path, input, cancel)
                    .await?
            }
            Task::Remote(q) if q.preset == "direct" => tokio::select! {
                _=cancel.cancelled()=>return Err("canceled"),
                r=direct(&q.url,path)=>r?,
            },
            Task::Remote(q) => {
                tokio::select! {
                    _=cancel.cancelled()=>return Err("canceled"),
                    r=safehttp::validate(&q.url)=>r?,
                }
                let (yt, ff) = self.tools().await;
                let fmt = if ff.available {
                    format(&q.preset)?
                } else {
                    "b"
                };
                let ffmpeg = if ff.available {
                    ff.path.clone()
                } else {
                    path.join("no-ffmpeg")
                };
                let mut args = vec![
                    "--ignore-config",
                    "--no-plugin-dirs",
                    "--no-playlist",
                    "--no-warnings",
                    "--no-overwrites",
                    "--restrict-filenames",
                    "--newline",
                    "--progress-template",
                    "download:tb:%(progress._percent_str)s",
                    "-o",
                    "media.%(ext)s",
                    "-f",
                    fmt,
                    "--ffmpeg-location",
                    ffmpeg.to_str().ok_or(FILE)?,
                ];
                if let Some(ext) = q.preset.strip_prefix("audio-") {
                    args.extend(["-x", "--audio-format", ext])
                }
                if q.subtitles {
                    args.extend(["--write-subs", "--sub-format", "vtt/srt"])
                }
                args.extend(["--", &q.url]);
                directory(path)?;
                companion::run(
                    &yt.path,
                    &args,
                    Some(path),
                    0,
                    Some(progress),
                    cancel,
                    Duration::from_secs(3600),
                )
                .await?;
            }
        }
        // Flush and publish off the runtime thread so cancellation stays responsive.
        let cancel = cancel.clone();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let publication = publish(dir.path(), &root, &id, &cancel)?;
            dir.close().map_err(|_| FILE)?;
            Ok(publication)
        })
        .await
        .map_err(|_| FILE)?
    }
}
fn directory(path: &Path) -> Result<PathBuf> {
    check_path(path).map_err(|_| "unsafe media directory")?;
    if !path.is_dir() {
        return Err(FILE);
    }
    path.canonicalize().map_err(|_| FILE)
}
fn prepare(stage: &Path) -> Result<()> {
    use std::path::Component;
    if !stage.is_absolute()
        || stage
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("unsafe download directory");
    }
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    let mut current = PathBuf::new();
    for part in stage.components() {
        current.push(part);
        if matches!(part, Component::Normal(_)) {
            if let Err(e) = builder.create(&current) {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(FILE);
                }
            }
            directory(&current)?;
        }
    }
    Ok(())
}
fn checked_file(path: &Path, root: &Path) -> Result<fs::File> {
    let file = open_file(path, root).map_err(|_| "unsafe or changed media file")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(FILE);
    }
    Ok(file)
}
fn same(file: &fs::File, path: &Path, root: &Path) -> Result<()> {
    let current = checked_file(path, root)?;
    if file_id(file).map_err(|_| FILE)? != file_id(&current).map_err(|_| FILE)? {
        return Err("media file changed");
    }
    Ok(())
}
// Keep rollback armed until the queue lock serializes completion against cancel().
struct Publication {
    root: PathBuf,
    files: Vec<String>,
    handles: Vec<fs::File>,
}
impl Drop for Publication {
    fn drop(&mut self) {
        for (name, file) in self.files.iter().zip(&self.handles) {
            let path = self.root.join(name);
            if same(file, &path, &self.root).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
    }
}
fn publish(dir: &Path, dest: &Path, id: &str, cancel: &CancellationToken) -> Result<Publication> {
    static OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^media\.(gif|mp4|mkv|webm|mov|m4a|aac|mp3|flac|ogg|opus|wav|m4v|(?:[a-zA-Z0-9_-]{1,32}\.)?(?:vtt|srt|ass|lrc|ttml))$").expect("valid static regex")
    });
    let stage = directory(dir)?;
    if !stage.starts_with(dest) || directory(dest)? != dest || stage == dest {
        return Err("unsafe staging directory");
    }
    let mut names = vec![];
    for e in dir.read_dir().map_err(|_| FILE)?.take(33) {
        let e = e.map_err(|_| FILE)?;
        let name = e.file_name().to_string_lossy().into_owned();
        if !e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) || !OUTPUT.is_match(&name) {
            return Err("unsafe or unsupported output");
        }
        names.push(name)
    }
    if !(1..=32).contains(&names.len()) {
        return Err("unexpected file count");
    }
    names.sort();
    let mut publication = Publication {
        root: dest.into(),
        files: vec![],
        handles: vec![],
    };
    for name in names {
        if cancel.is_cancelled() {
            return Err("canceled");
        }
        let source = dir.join(&name);
        let file = checked_file(&source, &stage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file.metadata().map_err(|_| FILE)?.nlink() != 1 {
                return Err("unexpected hard link in staging directory");
            }
        }
        if file.metadata().map_err(|_| FILE)?.len() == 0 {
            return Err(FILE);
        }
        #[cfg(unix)]
        file.sync_all().map_err(|_| FILE)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let writable = fs::File::options()
                .write(true)
                .custom_flags(0x200000)
                .open(&source)
                .map_err(|_| FILE)?;
            same(&writable, &source, &stage)?;
            writable.sync_all().map_err(|_| FILE)?;
        }
        let target = format!("{id}{}", &name[5..]);
        let path = dest.join(&target);
        same(&file, &source, &stage)?;
        if directory(dest)? != dest || cancel.is_cancelled() {
            return Err(FILE);
        }
        fs::hard_link(&source, &path).map_err(|_| FILE)?;
        publication.files.push(target);
        publication.handles.push(file);
        same(publication.handles.last().ok_or(FILE)?, &path, dest)?;
    }
    Ok(publication)
}
async fn direct(raw: &str, dir: &Path) -> Result<()> {
    const TYPES: &[(&str, &str)] = &[
        ("video/mp4", "mp4"),
        ("video/webm", "webm"),
        ("video/quicktime", "mov"),
        ("video/x-matroska", "mkv"),
        ("audio/mpeg", "mp3"),
        ("audio/mp4", "m4a"),
        ("audio/ogg", "ogg"),
        ("audio/wav", "wav"),
        ("audio/flac", "flac"),
        ("audio/aac", "aac"),
        ("audio/webm", "webm"),
    ];
    let root = directory(dir)?;
    let mut output = PathBuf::new();
    let (_, file) = safehttp::fetch(raw, 1 << 30, |r| {
        let kind = r
            .content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let url = safehttp::parse(&r.final_url)?;
        let suffix = Path::new(url.path())
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let (_, ext) = TYPES
            .iter()
            .find(|(t, e)| {
                r.status == 200
                    && (*t == kind
                        || kind == "application/octet-stream" && suffix.eq_ignore_ascii_case(e))
            })
            .ok_or("expected a direct media response")?;
        let mut opts = fs::File::options();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        if directory(dir)? != root {
            return Err(FILE);
        }
        output = dir.join(format!("media.{ext}"));
        let file = opts.open(&output).map_err(|_| FILE)?;
        same(&file, &output, &root)?;
        Ok(tokio::fs::File::from_std(file))
    })
    .await?;
    same(&file.into_std().await, &output, &root)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queue_and_shutdown() {
        let d = tempfile::tempdir().expect("create test directory");
        let m = Manager::new(d.path().into());
        let submit = || m.enqueue("direct".into(), Task::Remote(Download::default()));
        for i in 0..12 {
            assert_eq!(
                submit().expect("queue and shutdown fixture")["state"],
                if i < 2 { "running" } else { "queued" }
            )
        }
        assert_eq!(submit(), Err("queue unavailable"));
        let id = m.jobs.lock().expect("test lock poisoned")[2].id.clone();
        m.cancel(&id).expect("queue and shutdown fixture");
        assert!(m.cancel(&id).is_err());
        submit().expect("queue and shutdown fixture");
        m.close().await;
        assert!(m
            .jobs
            .lock()
            .expect("test lock poisoned")
            .iter()
            .all(|j| j.state == "canceled"));
        assert_eq!(submit(), Err("queue unavailable"));
    }
    #[test]
    fn private_publication() {
        let d = tempfile::tempdir().expect("create test directory");
        let dir = d.path().join("stage");
        fs::create_dir(&dir).expect("private publication fixture");
        let root = d
            .path()
            .canonicalize()
            .expect("private publication fixture");
        let publish = || publish(&dir, &root, "id", &CancellationToken::new());
        fs::write(dir.join("media.mp4"), "data").expect("private publication fixture");
        fs::write(dir.join("media.cmd"), "oops").expect("private publication fixture");
        assert!(publish().is_err());
        fs::remove_file(dir.join("media.cmd")).expect("private publication fixture");
        fs::write(dir.join("media.en.vtt"), "abc").expect("private publication fixture");
        fs::write(d.path().join("id.mp4"), "old").expect("private publication fixture");
        assert!(publish().is_err());
        assert!(!d.path().join("id.en.vtt").exists());
        fs::remove_file(d.path().join("id.mp4")).expect("private publication fixture");
        assert_eq!(
            publish().expect("private publication fixture").files,
            ["id.en.vtt", "id.mp4"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn reject_unsafe_output_paths() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().expect("create test directory");
        let outside = tempfile::tempdir().expect("create test directory");
        let alias = root.path().join("alias");
        symlink(outside.path(), &alias).expect("reject unsafe output paths fixture");
        assert!(prepare(&alias.join("downloads/.staging")).is_err());
        assert!(!outside.path().join("downloads").exists());
        fs::write(outside.path().join("media.mp4"), "file")
            .expect("reject unsafe output paths fixture");
        for path in [alias.as_path(), outside.path()] {
            assert!(publish(path, root.path(), "job", &CancellationToken::new()).is_err());
        }
        let stage = root.path().join("stage");
        fs::create_dir(&stage).expect("reject unsafe output paths fixture");
        symlink(outside.path().join("media.mp4"), stage.join("media.mp4"))
            .expect("reject unsafe output paths fixture");
        assert!(publish(&stage, root.path(), "job", &CancellationToken::new()).is_err());
        assert!(!root.path().join("job.mp4").exists());
    }
    #[test]
    fn rollback_before_commit() {
        let root = tempfile::tempdir().expect("create test directory");
        let stage = tempfile::tempdir_in(root.path()).expect("rollback before commit fixture");
        let dest = directory(root.path()).expect("rollback before commit fixture");
        fs::write(stage.path().join("media.mp4"), "data").expect("rollback before commit fixture");
        let cancel = CancellationToken::new();
        let pending =
            publish(stage.path(), &dest, "job", &cancel).expect("rollback before commit fixture");
        cancel.cancel();
        drop(pending);
        assert!(!dest.join("job.mp4").exists());
        assert!(publish(stage.path(), &dest, "job", &cancel).is_err());
    }
}
