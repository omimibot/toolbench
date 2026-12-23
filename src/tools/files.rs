use super::*;
use std::{
    fs::{File, Metadata},
    io,
};
use walkdir::WalkDir;
pub(super) fn link(m: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}
pub(super) fn directory(p: &Path) -> Result<()> {
    for part in p.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        let m = part.symlink_metadata()?;
        ensure!(
            m.is_dir() && !link(&m),
            "expected a directory without symlinks"
        )
    }
    Ok(())
}
fn root(q: &Query) -> Result<PathBuf> {
    let p = q.s("path");
    let err = "choose a directory without symlinks";
    ensure!(!p.trim().is_empty(), "{err}");
    let root = std::path::absolute(p).map_err(|_| anyhow!(err))?;
    directory(&root).map_err(|_| anyhow!(err))?;
    Ok(path_clean::clean(root))
}
fn checked(path: &Path, info: &Metadata) -> Result<File> {
    directory(
        path.parent()
            .ok_or_else(|| anyhow!("missing parent directory"))?,
    )?;
    ensure!(info.is_file() && !link(info), "file changed during scan");
    let mut opts = File::options();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x00200000);
    }
    let file = opts.open(path)?;
    let now = file.metadata()?;
    ensure!(now.is_file() && !link(&now), "file changed during scan");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            now.dev() == info.dev() && now.ino() == info.ino(),
            "file changed during scan"
        );
    }
    #[cfg(windows)]
    {
        use same_file::Handle;
        ensure!(
            now.len() == info.len()
                && now.modified()? == info.modified()?
                && Handle::from_file(file.try_clone()?)? == Handle::from_path(path)?,
            "file changed during scan"
        );
    }
    Ok(file)
}
fn hash(p: &Path, m: &Metadata, partial: bool) -> Result<String> {
    let n = if partial { m.len().min(4096) } else { m.len() };
    let mut h = Sha256::new();
    let mut f = checked(p, m)?.take(n + u64::from(!partial));
    ensure!(
        io::copy(&mut f, &mut h)? == n,
        "file changed during hashing"
    );
    Ok(HEXLOWER.encode(&h.finalize()))
}
fn walk(root: &Path) -> walkdir::IntoIter {
    WalkDir::new(root)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter()
}
fn top(items: impl IntoIterator<Item = (String, u64)>) -> Vec<Value> {
    let mut v = items.into_iter().collect::<Vec<_>>();
    v.sort_by_key(|p| std::cmp::Reverse(p.1));
    v.into_iter()
        .take(20)
        .map(|(p, n)| json!({"Path":p,"Bytes":n}))
        .collect()
}
pub(super) fn disk(q: &Query, dups: bool) -> Result<Value> {
    root(q).map_err(|_| anyhow!("choose a directory"))?;
    let root = path_clean::clean(q.s("path"));
    let (mut dirs, mut ext) = (
        BTreeMap::<String, u64>::new(),
        BTreeMap::<String, u64>::new(),
    );
    let mut sizes = BTreeMap::<u64, Vec<PathBuf>>::new();
    let mut files = Vec::new();
    let mut total = 0;
    let mut skipped = 0;
    let mut it = walk(&root);
    while let Some(entry) = it.next() {
        let e = match entry {
            Ok(e) => e,
            Err(e) if e.depth() == 0 => return Err(e.into()),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let p = e.path();
        let Ok(m) = p.symlink_metadata() else {
            skipped += 1;
            if e.file_type().is_dir() {
                it.skip_current_dir()
            }
            continue;
        };
        if link(&m) {
            if e.file_type().is_dir() {
                it.skip_current_dir()
            }
            continue;
        }
        if !m.is_file() {
            continue;
        }
        let p = p.strip_prefix(".").unwrap_or(p);
        let n = m.len();
        total += n;
        if dups {
            sizes.entry(n).or_default().push(p.to_owned());
            continue;
        }
        let i = files.partition_point(|(_, v)| *v >= n);
        if i < 20 {
            files.insert(i, (p.display().to_string(), n));
            files.truncate(20)
        }
        let name = e.file_name().to_string_lossy();
        let k = name
            .rfind('.')
            .map(|i| name[i..].to_lowercase())
            .unwrap_or_else(|| "(none)".into());
        *ext.entry(k).or_default() += n;
        for parent in p
            .ancestors()
            .skip(1)
            .take_while(|x| *x != root && x.parent().is_some())
        {
            *dirs.entry(parent.display().to_string()).or_default() += n
        }
    }
    if !dups {
        return Ok(
            json!({"bytes":total,"files":top(files),"directories":top(dirs),"extensions":top(ext),"skipped":skipped}),
        );
    }
    let mut groups = vec![];
    let mut savings = 0;
    for (n, paths) in sizes {
        let mut buckets = vec![paths];
        for partial in [true, false] {
            let mut next = vec![];
            for group in buckets.into_iter().filter(|g| g.len() > 1) {
                let mut by_hash = BTreeMap::<String, Vec<PathBuf>>::new();
                for p in group {
                    let sum = p
                        .symlink_metadata()
                        .ok()
                        .filter(|m| m.len() == n)
                        .and_then(|m| hash(&p, &m, partial).ok());
                    if let Some(key) = sum {
                        by_hash.entry(key).or_default().push(p)
                    } else {
                        skipped += 1
                    }
                }
                next.extend(by_hash.into_values().filter(|g| g.len() > 1))
            }
            buckets = next;
            if n <= 4096 {
                break;
            }
        }
        for g in buckets {
            let save = (g.len() - 1) as u64 * n;
            savings += save;
            groups.push(json!({"keep":g[0],"duplicates":g[1..],"bytes":save}))
        }
    }
    Ok(json!({"dry_run":true,"groups":groups,"potential_bytes":savings,"skipped":skipped}))
}
fn relative(root: &Path, p: &Path) -> Result<String> {
    Ok(p.strip_prefix(root)?
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR_STR, "/"))
}
pub(super) fn search(q: &Query) -> Result<Value> {
    let root = root(q)?;
    let query = q.s("query");
    ensure!(
        (1..=4096).contains(&query.len()),
        "enter a query of 1–4096 bytes"
    );
    let glob = Pattern::new(q.s("glob"), cfg!(windows))?;
    let pat = if q.b("regex") {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let re = regex::bytes::RegexBuilder::new(&pat)
        .case_insensitive(q.b("case_insensitive"))
        .build()?;
    let limit = |k, max| match q.n(k) {
        v if v > 0 && v <= max => v as usize,
        _ => max as usize,
    };
    let (files, size, hits) = (
        limit("max_files", 5000),
        limit("max_file_bytes", 4 << 20),
        limit("max_matches", 500),
    );
    let mut matches = vec![];
    let mut scanned = 0;
    let mut truncated = false;
    let mut candidates = 0;
    let mut data = vec![];
    let mut it = walk(&root);
    'files: for visited in 0.. {
        let Some(entry) = it.next() else { break };
        let e = match entry {
            Ok(e) => e,
            Err(e) if e.depth() == 0 => return Err(e.into()),
            Err(_) => {
                truncated = true;
                continue;
            }
        };
        if visited > 100000 {
            truncated = true;
            break;
        }
        let name = e.file_name().to_string_lossy();
        if matches!(&*name, ".git" | "node_modules")
            || visited > 0 && q.0["skip_hidden"] != false && name.starts_with('.')
        {
            if e.file_type().is_dir() {
                it.skip_current_dir()
            }
            continue;
        }
        let Ok(m) = e.path().symlink_metadata() else {
            truncated = true;
            if e.file_type().is_dir() {
                it.skip_current_dir()
            }
            continue;
        };
        if link(&m) {
            if e.file_type().is_dir() {
                it.skip_current_dir()
            }
            continue;
        }
        if !m.is_file() || !q.s("glob").is_empty() && !glob.matches(&name) {
            continue;
        }
        if candidates >= files {
            truncated = true;
            break;
        }
        candidates += 1;
        if m.len() > size as u64 {
            truncated = true;
            continue;
        }
        let Ok(mut f) = checked(e.path(), &m) else {
            truncated = true;
            continue;
        };
        data.resize(m.len() as usize, 0);
        let (head, tail) = data.split_at_mut(4096.min(m.len() as usize));
        if f.read_exact(head).is_err() {
            truncated = true;
            continue;
        }
        if head.contains(&0) {
            continue;
        }
        if f.read_exact(tail).is_err() {
            truncated = true;
            continue;
        }
        scanned += 1;
        let mut rest = data.as_slice();
        for line_no in 1.. {
            if rest.is_empty() {
                break;
            }
            let (line, next) = rest
                .iter()
                .position(|b| *b == 10)
                .map_or((rest, &[][..]), |i| (&rest[..i], &rest[i + 1..]));
            rest = next;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            for m in re.find_iter(line) {
                if matches.len() == hits {
                    truncated = true;
                    break 'files;
                }
                let start = m.start().saturating_sub(80);
                matches.push(json!({"file":relative(&root,e.path())?,"line":line_no,"column":m.start()+1,"snippet":String::from_utf8_lossy(&line[start..line.len().min(start+320)])}))
            }
        }
    }
    Ok(json!({"matches":matches,"files_scanned":scanned,"truncated":truncated}))
}
fn valid(s: &str) -> bool {
    !s.contains(['\\', ':', '\r', '\n', '\0'])
        && s.split('/')
            .all(|p| !matches!(p, "" | "." | "..") && !super::rename::reserved(p))
}
pub(super) fn manifest(q: &Query) -> Result<Value> {
    let root = root(q)?;
    let mut total = 0;
    let mut sum = |p: &Path, m: &Metadata| -> Result<String> {
        ensure!(m.len() <= (1 << 30) - total, "manifest exceeds 1 GiB");
        total += m.len();
        hash(p, m, false)
    };
    if q.s("mode") == "generate" {
        let mut out = String::new();
        let mut count = 0;
        let mut it = walk(&root);
        for visited in 1.. {
            let Some(e) = it.next() else { break };
            let e = e?;
            ensure!(visited <= 100000, "too many directory entries");
            let p = e.path();
            let m = p.symlink_metadata()?;
            if link(&m) {
                if e.file_type().is_dir() {
                    it.skip_current_dir()
                }
                continue;
            }
            if !m.is_file() {
                continue;
            }
            let name = relative(&root, p)?;
            ensure!(
                p.to_str().is_some() && valid(&name),
                "unsupported manifest filename"
            );
            ensure!(
                count < 5000 && out.len() + 67 + name.len() <= 2 << 20,
                "manifest exceeds 5000 files or 2 MiB"
            );
            out.push_str(&format!("{}  {name}\n", sum(p, &m)?));
            count += 1;
        }
        return Ok(json!({"manifest":out,"files":count,"bytes":total}));
    }
    ensure!(q.s("mode") == "verify", "choose generate or verify");
    let mut results = vec![];
    let mut counts = BTreeMap::from([("OK", 0), ("MISMATCH", 0), ("MISSING", 0), ("UNSAFE", 0)]);
    for line in q
        .s("manifest")
        .split('\n')
        .map(|s| s.strip_suffix('\r').unwrap_or(s))
        .filter(|s| !s.is_empty())
    {
        ensure!(results.len() < 5000, "maximum 5000 entries");
        ensure!(
            line.len() >= 67 && matches!(&line.as_bytes()[64..66], b"  " | b" *"),
            "expected SHA256SUMS lines"
        );
        ensure!(
            line.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit),
            "invalid SHA-256 digest"
        );
        let name = &line[66..];
        let mut status = "UNSAFE";
        if valid(name) {
            let mut p = root.clone();
            let mut parts = name.split('/').peekable();
            while let Some(part) = parts.next() {
                p.push(part);
                let m = match p.symlink_metadata() {
                    Ok(m) if !link(&m) => m,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        status = "MISSING";
                        break;
                    }
                    _ => break,
                };
                if parts.peek().is_some() {
                    if !m.is_dir() {
                        break;
                    }
                } else if m.is_file() {
                    status = if sum(&p, &m)?.eq_ignore_ascii_case(&line[..64]) {
                        "OK"
                    } else {
                        "MISMATCH"
                    }
                }
            }
        }
        *counts.entry(status).or_default() += 1;
        results.push(json!({"file":name,"status":status}))
    }
    ensure!(!results.is_empty(), "paste a SHA256SUMS manifest");
    Ok(json!({"counts":counts,"results":results,"files":results.len(),"bytes":total}))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn duplicate_prefix_and_search() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        for (k, c) in [("a.txt", "b"), ("b.txt", "b"), ("c.txt", "c")] {
            fs::write(root.join(k), "a".repeat(4096) + c)?
        }
        let q = Query(json!({"path":root}));
        assert_eq!(disk(&q, true)?["potential_bytes"], 4097);
        assert_eq!(disk(&q, false)?["bytes"], 4097 * 3);
        for name in ["sub/a.go", ".hidden.go", ".git/a.go", "node_modules/a.go"] {
            let p = root.join(name);
            fs::create_dir_all(p.parent().unwrap())?;
            fs::write(p, "first\r\n  Foo. foo.")?
        }
        fs::write(root.join("binary.go"), "foo.\0")?;
        let mut q =
            Query(json!({"path":root,"glob":"*.go","query":"foo.","case_insensitive":true}));
        let d = search(&q)?;
        assert_eq!(d["files_scanned"], 1);
        assert_eq!(d["matches"].as_array().unwrap().len(), 2);
        assert_eq!(d["matches"][0]["column"], 3);
        q.0["skip_hidden"] = json!(false);
        q.0["max_matches"] = json!(1);
        assert_eq!(search(&q)?["truncated"], true);
        q.0["max_file_bytes"] = json!(1);
        assert_eq!(search(&q)?["files_scanned"], 0);
        q.0["glob"] = json!("[");
        assert!(search(&q).is_err());
        Ok(())
    }
    #[test]
    fn manifest_paths() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        fs::create_dir(root.join("sub"))?;
        fs::write(root.join("sub/a b"), "abc")?;
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  ";
        let data = manifest(&Query(json!({"path":root,"mode":"generate"})))?;
        assert_eq!(data["manifest"], format!("{sum}sub/a b\n"));
        let mut input = format!("{sum}sub/a b\n{} *sub/a b\r\n", "0".repeat(64));
        for p in [
            "missing",
            "../escape",
            "/abs",
            "C:\\demo",
            "sub/../a",
            "sub",
        ] {
            input.push_str(&format!("{sum}{p}\n"))
        }
        let out = manifest(&Query(
            json!({"path":root,"mode":"verify","manifest":input}),
        ))?;
        assert_eq!(
            out["counts"],
            json!({"OK":1,"MISMATCH":1,"MISSING":1,"UNSAFE":5})
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root, root.join("alias"))?;
            let q = Query(json!({"path":root.join("alias/sub"),"query":"a","mode":"generate"}));
            assert!(manifest(&q).is_err() && search(&q).is_err() && disk(&q, true).is_err());
            let v = manifest(&Query(
                json!({"path":root,"mode":"verify","manifest":format!("{sum}alias/sub/a b")}),
            ))?;
            assert_eq!(v["counts"]["UNSAFE"], 1)
        }
        Ok(())
    }
}
