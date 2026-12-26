use super::*;
use files::{directory, link};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, sync::LazyLock};

#[derive(Serialize, Deserialize, PartialEq)]
struct Change {
    before: PathBuf,
    after: PathBuf,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    conflict: String,
    dir: bool,
    size: i64,
    modified: i64,
}
#[derive(Serialize, Deserialize, PartialEq)]
struct Batch {
    root: PathBuf,
    rows: Vec<Change>,
    ready: bool,
}
#[derive(Default)]
pub(crate) struct Renamer {
    pending: Option<(String, Query, Batch)>,
}
fn nonce() -> Result<String> {
    let mut buf = [0; 16];
    getrandom::fill(&mut buf).map_err(|_| anyhow!("random source unavailable"))?;
    Ok(HEXLOWER.encode(&buf))
}
fn stamp(m: &fs::Metadata) -> Result<i64> {
    Ok(match m.modified()?.duration_since(std::time::UNIX_EPOCH) {
        Ok(t) => t.as_nanos() as i64,
        Err(e) => (e.duration().as_nanos() as i64).wrapping_neg(),
    })
}
fn safe_root(p: &Path) -> Result<()> {
    ensure!(
        p.is_absolute() && p.parent().is_some() && path_clean::clean(p) == p,
        "choose an absolute non-root directory"
    );
    directory(p)
}
pub(super) fn reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n))
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(char::is_control)
        && !reserved(name)
}
fn relative(p: &Path) -> bool {
    p.to_str()
        .is_some_and(|s| s.split(std::path::MAIN_SEPARATOR).all(valid))
}
fn transform(q: &Query, re: Option<&Regex>, name: &str, i: usize, dir: bool) -> Result<String> {
    static PLACE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{(name|ext|n|n:03)\}").expect("valid static regex"));
    let mut s = name.to_owned();
    if !q.s("find").is_empty() {
        s = if let Some(re) = re {
            re.replace_all(name, q.s("replace")).into_owned()
        } else {
            name.replace(q.s("find"), q.s("replace"))
        };
    }
    if !q.s("template").is_empty() {
        let split = s.rfind('.').filter(|i| !dir && *i > 0).unwrap_or(s.len());
        let mut out = String::new();
        let mut last = 0;
        let template = q.s("template");
        for m in PLACE.find_iter(template) {
            out.push_str(&template[last..m.start()]);
            match m.as_str() {
                "{name}" => out.push_str(&s[..split]),
                "{ext}" => out.push_str(&s[split..]),
                "{n:03}" => out.push_str(&format!("{i:03}")),
                _ => out.push_str(&i.to_string()),
            }
            ensure!(out.len() <= 1024, "generated filename too long");
            last = m.end()
        }
        out.push_str(&template[last..]);
        s = out
    }
    Ok(match q.s("case") {
        "lower" => s.to_lowercase(),
        "upper" => s.to_uppercase(),
        "title" => {
            let mut start = true;
            s.to_lowercase()
                .chars()
                .map(|c| {
                    let upper = start;
                    start = if c.is_ascii() {
                        !c.is_alphanumeric() && c != '_'
                    } else {
                        c.is_whitespace()
                    };
                    if upper {
                        c.to_uppercase()
                            .next()
                            .expect("uppercase mapping is nonempty")
                    } else {
                        c
                    }
                })
                .collect()
        }
        _ => s,
    })
}
fn plan(q: &Query, journal: &Path) -> Result<Batch> {
    let root = path_clean::clean(q.s("path"));
    safe_root(&root)?;
    let re = q.b("regex").then(|| Regex::new(q.s("find"))).transpose()?;
    ensure!(
        matches!(q.s("case"), "" | "none" | "lower" | "upper" | "title"),
        "invalid case transform"
    );
    ensure!(
        q.s("find").len() + q.s("replace").len() + q.s("template").len() <= 1024,
        "rename rule too long"
    );
    let journal = journal.to_string_lossy().to_lowercase();
    let mut rows = vec![];
    let mut changed = false;
    let mut count = 0;
    let mut stack = vec![(PathBuf::new(), PathBuf::new())];
    while let Some((rel, parent)) = stack.pop() {
        let dir = root.join(&rel);
        safe_root(&dir)?;
        let mut entries = vec![];
        for entry in fs::read_dir(dir)? {
            count += 1;
            ensure!(count <= 10000, "limit of 10000 entries exceeded");
            entries.push(entry?)
        }
        entries.sort_by_key(|e| e.file_name());
        let mut targets = BTreeMap::<String, Vec<usize>>::new();
        let mut children = vec![];
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow!("unsafe entry or symlink"))?;
            let before = rel.join(&name);
            let m = entry.path().symlink_metadata()?;
            ensure!(
                entry.file_type()?.is_dir() == m.is_dir(),
                "entry type changed: {}",
                before.display()
            );
            ensure!(
                valid(&name) && !link(&m) && (m.is_file() || m.is_dir()),
                "unsafe entry or symlink: {}",
                before.display()
            );
            if m.is_dir() && !q.b("include_dirs") {
                targets
                    .entry(name.to_lowercase())
                    .or_default()
                    .push(usize::MAX);
                children.push((before, parent.join(name)));
                continue;
            }
            let next = transform(q, re.as_ref(), &name, rows.len() + 1, m.is_dir())?;
            ensure!(next.len() <= 1024, "generated filename too long");
            let after = path_clean::clean(parent.join(&next));
            if m.is_dir() {
                children.push((before.clone(), after.clone()))
            }
            for p in [&before, &after] {
                let abs = root.join(p).to_string_lossy().to_lowercase();
                ensure!(
                    abs != journal
                        && !(m.is_dir()
                            && journal.starts_with(&(abs + std::path::MAIN_SEPARATOR_STR))),
                    "undo journal must be outside renamed entries"
                )
            }
            targets
                .entry(next.to_lowercase())
                .or_default()
                .push(rows.len());
            changed |= next != name;
            rows.push(Change {
                before,
                after,
                dir: m.is_dir(),
                size: m.len() as i64,
                modified: stamp(&m)?,
                conflict: if reserved(&next) {
                    "Reserved Windows device name".into()
                } else if next.ends_with(['.', ' ']) {
                    "Trailing dot or space".into()
                } else if valid(&next) {
                    String::new()
                } else {
                    "Invalid filename".into()
                },
            })
        }
        for ids in targets.into_values().filter(|v| v.len() > 1) {
            for i in ids {
                if let Some(row) = rows.get_mut(i) {
                    if row.conflict.is_empty() {
                        row.conflict = "Destination collision (case-insensitive)".into()
                    }
                }
            }
        }
        if q.b("recursive") {
            stack.extend(children.into_iter().rev())
        }
    }
    Ok(Batch {
        root,
        ready: changed && rows.iter().all(|r| r.conflict.is_empty()),
        rows,
    })
}
fn move_free(from: &Path, to: &Path) -> Result<()> {
    safe_root(
        from.parent()
            .ok_or_else(|| anyhow!("missing parent directory"))?,
    )?;
    ensure!(!link(&from.symlink_metadata()?), "symlink rejected");
    ensure!(
        matches!(to.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "destination unavailable: {}",
        to.display()
    );
    fs::rename(from, to)?;
    Ok(())
}
impl Batch {
    fn execute(&self, undo: bool, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut groups: Vec<Vec<(PathBuf, PathBuf)>> = vec![];
        for r in &self.rows {
            ensure!(
                relative(&r.before) && relative(&r.after),
                "unsafe journal path"
            );
            let mut from = self.root.join(&r.before);
            let mut to = from.with_file_name(
                r.after
                    .file_name()
                    .ok_or_else(|| anyhow!("invalid journal filename"))?,
            );
            if from == to {
                continue;
            }
            if undo {
                std::mem::swap(&mut from, &mut to)
            }
            if groups
                .last()
                .is_none_or(|g| g[0].0.parent() != from.parent())
            {
                groups.push(vec![])
            }
            groups
                .last_mut()
                .expect("a sibling group was just selected or created")
                .push((from, to))
        }
        // Stage siblings together. Apply children first and restore parents first.
        if !undo {
            groups.reverse()
        }
        let mut done = vec![];
        let result = (|| {
            for group in groups {
                let mut finish = vec![];
                for (from, to) in group {
                    let tmp = from.with_file_name(format!(".toolbench-{}", nonce()?));
                    move_free(&from, &tmp)?;
                    done.push((from, tmp.clone()));
                    finish.push((tmp, to))
                }
                for (from, to) in finish {
                    move_free(&from, &to)?;
                    done.push((from, to))
                }
            }
            commit()
        })();
        if let Err(mut err) = result {
            for (from, to) in done.into_iter().rev() {
                if let Err(e) = move_free(&to, &from) {
                    err = anyhow!("{err}\nrollback {}: {e}", to.display())
                }
            }
            return Err(err);
        }
        Ok(())
    }
    fn save(&self, path: &Path) -> Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| anyhow!("missing parent directory"))?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
        directory(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.write_all(b"\n")?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        if let Ok(f) = fs::File::open(dir) {
            let _ = f.sync_all();
        }
        Ok(())
    }
}
impl Renamer {
    pub(super) fn run(&mut self, action: &str, q: &Query) -> Result<Value> {
        let path = crate::config::data_dir()
            .ok_or_else(|| anyhow!("configuration directory unavailable"))?
            .join("rename-undo.json");
        self.at(action, q, &path)
    }
    fn at(&mut self, action: &str, q: &Query, path: &Path) -> Result<Value> {
        match action {
            "preview" => {
                self.pending = None;
                let batch = plan(q, path)?;
                let token = if batch.ready { nonce()? } else { String::new() };
                let out = json!({"rows":batch.rows,"root":batch.root,"ready":batch.ready,"preview":token});
                if batch.ready {
                    self.pending = Some((token, Query(q.0.clone()), batch))
                }
                Ok(out)
            }
            "apply" => {
                ensure!(
                    self.pending.as_ref().is_some_and(|p| p.0 == q.s("preview")),
                    "fresh conflict-free preview required"
                );
                let (_, request, pending) = self
                    .pending
                    .take()
                    .ok_or_else(|| anyhow!("missing preview"))?;
                let batch = plan(&request, path)?;
                ensure!(batch == pending, "directory changed, preview again");
                batch.execute(false, || batch.save(path))?;
                Ok(json!({"applied":true}))
            }
            _ => {
                let m = match path.symlink_metadata() {
                    Err(e) if action == "history" && e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(json!({"available":false}))
                    }
                    m => m?,
                };
                ensure!(m.is_file() && !link(&m), "invalid undo journal");
                let b: Batch =
                    serde_json::from_reader(std::io::BufReader::new(fs::File::open(path)?))
                        .map_err(|_| anyhow!("invalid undo journal"))?;
                ensure!(b.ready && b.rows.len() <= 10000, "invalid undo journal");
                if action == "history" {
                    return Ok(json!({"available":true,"root":b.root,"rows":b.rows}));
                }
                self.pending = None;
                safe_root(&b.root)?;
                for row in &b.rows {
                    ensure!(
                        relative(&row.after) && relative(&row.before),
                        "invalid journal"
                    );
                    let p = b.root.join(&row.after);
                    safe_root(
                        p.parent()
                            .ok_or_else(|| anyhow!("missing parent directory"))?,
                    )?;
                    let m = p.symlink_metadata()?;
                    ensure!(
                        !link(&m)
                            && m.is_dir() == row.dir
                            && (row.dir
                                || m.is_file()
                                    && m.len() as i64 == row.size
                                    && stamp(&m)? == row.modified),
                        "entry changed: {}",
                        row.after.display()
                    )
                }
                b.execute(true, || Ok(fs::remove_file(path)?))?;
                Ok(json!({"undone":true}))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swap_rollback_and_stale_preview() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let other = tempfile::tempdir()?;
        let journal = other.path().join("undo");
        for name in ["ab", "ba"] {
            fs::write(root.join(name), name)?
        }
        let q = Query(json!({"path":root,"regex":true,"find":"(.)(.)","replace":"$2$1"}));
        let mut r = Renamer::default();
        let token = |r: &mut Renamer| -> Result<Query> {
            Ok(Query(
                json!({"preview":r.at("preview",&q,&journal)?["preview"]}),
            ))
        };
        let t = token(&mut r)?;
        r.at("apply", &t, &journal)?;
        assert_eq!(fs::read(root.join("ab"))?, b"ba");
        Renamer::default().at("undo", &q, &journal)?;
        assert_eq!(fs::read(root.join("ab"))?, b"ab");
        let t = token(&mut r)?;
        fs::write(root.join("ab"), "changed")?;
        assert_eq!(
            r.at("apply", &t, &journal).unwrap_err().to_string(),
            "directory changed, preview again"
        );
        let b = plan(&q, &journal)?;
        assert!(b.execute(false, || bail!("commit failure")).is_err());
        assert_eq!(fs::read(root.join("ab"))?, b"changed");
        assert_eq!(fs::read(root.join("ba"))?, b"ba");
        Ok(())
    }
    #[test]
    fn nested_and_guards() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let other = tempfile::tempdir()?;
        let journal = other.path().join("undo");
        fs::create_dir_all(root.join("docs/notes"))?;
        fs::write(root.join("docs/notes/a.txt"), "ok")?;
        let q = Query(
            json!({"path":root,"case":"upper","recursive":true,"include_dirs":true,"template":"{n:03}-{name}{ext}"}),
        );
        let b = plan(&q, &journal)?;
        b.execute(false, || b.save(&journal))?;
        assert!(root.join("001-DOCS/002-NOTES/003-A.TXT").is_file());
        Renamer::default().at("undo", &q, &journal)?;
        assert!(root.join("docs/notes/a.txt").is_file());
        fs::write(root.join("a"), "a")?;
        fs::write(root.join("B"), "b")?;
        for dest in ["b", "docs", "../escape", "..", ""] {
            assert!(
                !plan(
                    &Query(json!({"path":root,"find":"a","replace":dest})),
                    &journal
                )?
                .ready
            )
        }
        for p in [".", "a/../b", "../file", "x:stream", "file."] {
            assert!(!relative(Path::new(p)))
        }
        Ok(())
    }
}
