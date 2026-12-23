use super::*;
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Transcode {
    input: String,
    preset: String,
    start: String,
    end: String,
}
fn preset(name: &str) -> Result<&'static [&'static str]> {
    Ok(match name {
        "audio-mp3" => &["-vn", "-c:a", "libmp3lame", "media.mp3"],
        "audio-m4a" => &["-vn", "-c:a", "aac", "media.m4a"],
        "audio-wav" => &["-vn", "-c:a", "pcm_s16le", "media.wav"],
        "video-720p" => &[
            "-vf",
            "scale=-2:720",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "media.mp4",
        ],
        "video-480p" => &[
            "-vf",
            "scale=-2:480",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "media.mp4",
        ],
        "gif" => &["-an", "-vf", "fps=12,scale=480:-1", "media.gif"],
        _ => return Err("unknown transcode preset"),
    })
}
fn seconds(s: &str) -> Result<f64> {
    if s.is_empty() {
        return Ok(0.);
    }
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,9}|[0-9]{2}:[0-5][0-9]:[0-5][0-9])(\.[0-9]{1,6})?$")
            .expect("valid static regex")
    });
    if !TIME.is_match(s) {
        return Err("expected HH:MM:SS or seconds");
    }
    s.split(':').try_fold(0., |n, v| {
        Ok(n * 60.
            + v.parse::<f64>()
                .map_err(|_| "expected HH:MM:SS or seconds")?)
    })
}
fn local(s: &str) -> Result<()> {
    let path = Path::new(s);
    let rest = if cfg!(windows) {
        s.get(2..).unwrap_or(s)
    } else {
        s
    };
    if !path.is_absolute() || s.replace('\\', "/").starts_with("//") || rest.contains(':') {
        return Err("use an absolute local path");
    }
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("expected a regular local file, without symlinks");
    }
    Ok(())
}
impl Manager {
    pub async fn transcode(self: &Arc<Self>, q: Transcode) -> Result<Value> {
        preset(&q.preset)?;
        local(&q.input)?;
        let start = seconds(&q.start)?;
        if seconds(&q.end)? <= start && !q.end.is_empty() {
            return Err("end must follow start");
        }
        if !self.tools().await.1.available {
            return Err("ffmpeg unavailable");
        }
        self.enqueue(q.preset.clone(), Task::Local(q))
    }
}
impl Transcode {
    pub(super) async fn run(&self, ff: &Path, dir: &Path) -> Result<()> {
        local(&self.input)?;
        const FORMATS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,ogg,wav,flac,mp3,aac,mpeg,mpegts,gif,asf,flv";
        let mut args = vec![
            "-nostdin",
            "-n",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            FORMATS,
            "-i",
            &self.input,
        ];
        if !self.start.is_empty() {
            args.extend(["-ss", &self.start]);
        }
        if !self.end.is_empty() {
            args.extend(["-to", &self.end]);
        }
        args.extend_from_slice(preset(&self.preset)?);
        companion::run(ff, &args, Some(dir), 64 << 10, None)
            .await
            .map_err(|_| "ffmpeg conversion failed")?;
        Ok(())
    }
}
