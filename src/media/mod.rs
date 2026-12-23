mod companion;
mod transcode;
use crate::safehttp;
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
    Local(Transcode),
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
                let result = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => Err("canceled"),
                    r = timeout(Duration::from_secs(3600), mgr.run(&id, task, &progress, &cancel)) => {
                        r.unwrap_or(Err("context deadline exceeded"))
                    }
                };
                let mut jobs = mgr.jobs();
                let Some(job) = jobs.iter_mut().find(|j| j.id == id) else { return };
                match result {
                    Ok(files) => {
                        job.state = "done";
                        job.files = files;
                        progress.store(100, Ordering::Relaxed);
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
    ) -> Result<Vec<String>> {
        if !self.dir.is_absolute() {
            return Err("download directory unavailable");
        }
        let stage = self.dir.join(".staging");
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        for d in [&self.dir, &stage] {
            builder.create(d).map_err(|_| FILE)?;
            if !d.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Err("unsafe download directory");
            }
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
        match task {
            Task::Local(q) => q.run(&self.tools().await.1.path, path).await?,
            Task::Remote(q) if q.preset == "direct" => direct(&q.url, path).await?,
            Task::Remote(q) => {
                safehttp::validate(&q.url).await?;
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
                companion::run(&yt.path, &args, Some(path), 0, Some(progress))
                    .await
                    .map_err(|_| "media download failed")?;
            }
        }
        publish(path, &self.dir, id, cancel)
    }
}
fn publish(dir: &Path, dest: &Path, id: &str, cancel: &CancellationToken) -> Result<Vec<String>> {
    static OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^media\.(gif|mp4|mkv|webm|mov|m4a|aac|mp3|flac|ogg|opus|wav|m4v|(?:[a-zA-Z0-9_-]{1,32}\.)?(?:vtt|srt|ass|lrc|ttml))$").expect("valid static regex")
    });
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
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
    let mut files: Vec<String> = vec![];
    for name in names {
        let target = format!("{id}{}", &name[5..]);
        if cancel.is_cancelled() || fs::hard_link(dir.join(name), dest.join(&target)).is_err() {
            for f in files {
                let _ = fs::remove_file(dest.join(f));
            }
            return Err(FILE);
        }
        files.push(target)
    }
    Ok(files)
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
    safehttp::fetch(raw, 1 << 30, |r| {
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
        opts.open(dir.join(format!("media.{ext}")))
            .map(tokio::fs::File::from_std)
            .map_err(|_| FILE)
    })
    .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queue_and_shutdown() {
        let d = tempfile::tempdir().unwrap();
        let m = Manager::new(d.path().into());
        let submit = || m.enqueue("direct".into(), Task::Remote(Download::default()));
        for i in 0..12 {
            assert_eq!(
                submit().unwrap()["state"],
                if i < 2 { "running" } else { "queued" }
            )
        }
        assert_eq!(submit(), Err("queue unavailable"));
        let id = m.jobs.lock().unwrap()[2].id.clone();
        m.cancel(&id).unwrap();
        assert!(m.cancel(&id).is_err());
        submit().unwrap();
        m.close().await;
        assert!(m.jobs.lock().unwrap().iter().all(|j| j.state == "canceled"));
        assert_eq!(submit(), Err("queue unavailable"));
    }
    #[test]
    fn private_publication() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("stage");
        fs::create_dir(&dir).unwrap();
        let publish = || publish(&dir, d.path(), "id", &CancellationToken::new());
        fs::write(dir.join("media.mp4"), "data").unwrap();
        fs::write(dir.join("media.cmd"), "oops").unwrap();
        assert!(publish().is_err());
        fs::remove_file(dir.join("media.cmd")).unwrap();
        fs::write(dir.join("media.en.vtt"), "abc").unwrap();
        fs::write(d.path().join("id.mp4"), "old").unwrap();
        assert!(publish().is_err());
        assert!(!d.path().join("id.en.vtt").exists());
        fs::remove_file(d.path().join("id.mp4")).unwrap();
        assert_eq!(publish().unwrap(), ["id.en.vtt", "id.mp4"]);
    }
}
