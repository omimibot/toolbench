use super::*;
use std::time::{Duration, Instant};
use std::{
    fs::{File, Metadata},
    io,
};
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
const MAX_DEPTH: usize = 64;
struct Scan {
    pending: Vec<(PathBuf, usize)>,
    deadline: Instant,
    remaining: usize,
    path_bytes: usize,
    skipped: usize,
    skipped_dirs: usize,
    truncated: bool,
}
impl Scan {
    fn new(root: &Path) -> Self {
        Self {
            pending: vec![(root.to_owned(), 0)],
            deadline: Instant::now() + Duration::from_secs(10),
            remaining: 100_000,
            path_bytes: 32 << 20,
            skipped: 0,
            skipped_dirs: 0,
            truncated: false,
        }
    }
    fn report(&self, mut result: Value) -> Value {
        result["skipped"] = json!(self.skipped);
        result["skipped_dirs"] = json!(self.skipped_dirs);
        result["truncated"] = json!(self.truncated || self.skipped > 0);
        result
    }
    fn expired(&mut self) -> bool {
        let expired = Instant::now() >= self.deadline;
        self.truncated |= expired;
        expired
    }
    // Charge entries before sorting, including errors and filtered children.
    fn next_file(&mut self, search: Option<&Query>) -> Option<(PathBuf, Metadata)> {
        while let Some((p, depth)) = self.pending.pop() {
            if self.expired() {
                break;
            }
            let Ok(m) = p.symlink_metadata() else {
                self.skipped += 1;
                continue;
            };
            if link(&m) {
                self.skipped += 1;
                continue;
            }
            if m.is_file() {
                return Some((p, m));
            }
            if !m.is_dir() {
                continue;
            }
            if depth >= MAX_DEPTH || self.remaining == 0 {
                self.skipped_dirs += 1;
                self.skipped += 1;
                self.truncated = true;
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&p) else {
                self.skipped_dirs += 1;
                self.skipped += 1;
                continue;
            };
            let start = self.pending.len();
            for entry in entries {
                if self.remaining == 0 || self.expired() {
                    self.truncated = true;
                    break;
                }
                self.remaining -= 1;
                let Ok(e) = entry else {
                    self.skipped += 1;
                    continue;
                };
                if let Some(q) = search {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    if matches!(&*name, ".git" | "node_modules")
                        || q.0["skip_hidden"] != false && name.starts_with('.')
                    {
                        continue;
                    }
                }
                let path = e.path();
                let Some(left) = self.path_bytes.checked_sub(path.as_os_str().len()) else {
                    self.remaining = 0;
                    self.truncated = true;
                    break;
                };
                self.path_bytes = left;
                self.pending.push((path, depth + 1));
            }
            self.pending[start..].sort_unstable_by(|a, b| b.0.cmp(&a.0));
        }
        None
    }
    fn hash(&mut self, p: &Path, m: &Metadata, partial: bool) -> Result<String> {
        let n = if partial { m.len().min(4096) } else { m.len() };
        let mut f = checked(p, m)?.take(n.saturating_add(u64::from(!partial)));
        let mut h = Sha256::new();
        let mut buf = [0; 65536];
        let mut read = 0;
        loop {
            ensure!(!self.expired(), "scan deadline exceeded");
            let len = f.read(&mut buf)?;
            if len == 0 {
                break;
            }
            h.update(&buf[..len]);
            read += len as u64;
        }
        ensure!(read == n, "file changed during hashing");
        Ok(HEXLOWER.encode(&h.finalize()))
    }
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
    let mut total = 0u64;
    let mut scan = Scan::new(&root);
    while let Some((path, m)) = scan.next_file(None) {
        let p = path.as_path();
        let p = p.strip_prefix(".").unwrap_or(p);
        let n = m.len();
        let Some(next_total) = total.checked_add(n) else {
            scan.truncated = true;
            break;
        };
        total = next_total;
        if dups {
            // Duplicate paths must round-trip through JSON without aliasing
            // distinct on-disk names via Unicode replacement characters.
            if p.to_str().is_none() {
                scan.skipped += 1;
                continue;
            }
            sizes.entry(n).or_default().push(p.to_owned());
            continue;
        }
        let i = files.partition_point(|(_, v)| *v >= n);
        if i < 20 {
            files.insert(i, (p.display().to_string(), n));
            files.truncate(20)
        }
        let name = p.file_name().unwrap_or_default().to_string_lossy();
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
        return Ok(scan.report(
            json!({"bytes":total,"files":top(files),"directories":top(dirs),"extensions":top(ext)}),
        ));
    }
    let mut groups = vec![];
    let mut savings = 0;
    'sizes: for (n, paths) in sizes {
        if paths.len() < 2 {
            continue;
        }
        let mut buckets = vec![paths];
        for partial in [true, false] {
            let mut next = vec![];
            for group in buckets.into_iter().filter(|g| g.len() > 1) {
                let mut by_hash = BTreeMap::<String, Vec<PathBuf>>::new();
                for p in group {
                    if scan.expired() {
                        break 'sizes;
                    }
                    let sum = p
                        .symlink_metadata()
                        .ok()
                        .filter(|m| m.len() == n)
                        .and_then(|m| scan.hash(&p, &m, partial).ok());
                    if let Some(key) = sum {
                        by_hash.entry(key).or_default().push(p)
                    } else {
                        scan.skipped += 1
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
    Ok(scan.report(json!({"dry_run":true,"groups":groups,"potential_bytes":savings})))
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

    let mut candidates = 0;
    let mut data = vec![];
    let mut scan = Scan::new(&root);
    'files: while let Some((path, m)) = scan.next_file(Some(q)) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !q.s("glob").is_empty() && !glob.matches(&name) {
            continue;
        }
        if candidates >= files {
            scan.truncated = true;
            break;
        }
        candidates += 1;
        if m.len() > size as u64 {
            scan.skipped += 1;
            continue;
        }
        let Ok(mut f) = checked(&path, &m) else {
            scan.skipped += 1;
            continue;
        };
        data.resize(m.len() as usize, 0);
        let (head, tail) = data.split_at_mut(4096.min(m.len() as usize));
        if f.read_exact(head).is_err() {
            scan.skipped += 1;
            continue;
        }
        if head.contains(&0) {
            continue;
        }
        if f.read_exact(tail).is_err() {
            scan.skipped += 1;
            continue;
        }
        scanned += 1;
        let mut rest = data.as_slice();
        for line_no in 1.. {
            if line_no % 1024 == 1 && scan.expired() {
                break 'files;
            }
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
                if matches.len() == hits || scan.expired() {
                    scan.truncated = true;
                    break 'files;
                }
                let start = m.start().saturating_sub(80);
                matches.push(json!({"file":relative(&root,&path)?,"line":line_no,"column":m.start()+1,"snippet":String::from_utf8_lossy(&line[start..line.len().min(start+320)])}))
            }
        }
    }
    Ok(scan.report(json!({"matches":matches,"files_scanned":scanned})))
}
fn valid(s: &str) -> bool {
    !s.contains(['\\', ':', '\r', '\n', '\0'])
        && s.split('/')
            .all(|p| !matches!(p, "" | "." | "..") && !super::rename::reserved(p))
}
pub(super) fn manifest(q: &Query) -> Result<Value> {
    let root = root(q)?;
    let mut total = 0;
    let mut scan = Scan::new(&root);
    if q.s("mode") == "generate" {
        let mut out = String::new();
        let mut count = 0;
        while let Some((path, m)) = scan.next_file(None) {
            let p = path.as_path();
            let name = relative(&root, p)?;
            if p.to_str().is_none() || !valid(&name) {
                scan.skipped += 1;
                continue;
            }
            if count >= 5000 || out.len() + 67 + name.len() > 2 << 20 || m.len() > (1 << 30) - total
            {
                scan.truncated = true;
                break;
            }
            let Ok(sum) = scan.hash(p, &m, false) else {
                scan.skipped += 1;
                continue;
            };
            total += m.len();
            out.push_str(&format!("{sum}  {name}\n"));
            count += 1;
        }
        return Ok(scan.report(json!({"manifest":out,"files":count,"bytes":total})));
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
        if scan.expired() {
            break;
        }
        if valid(name) && name.split('/').count() <= MAX_DEPTH {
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
                    Err(_) => {
                        scan.skipped += 1;
                        break;
                    }
                    _ => break,
                };
                if parts.peek().is_some() {
                    if !m.is_dir() {
                        break;
                    }
                } else if m.is_file() {
                    if m.len() > (1 << 30) - total {
                        scan.truncated = true;
                        break;
                    }
                    total += m.len();
                    status = match scan.hash(&p, &m, false) {
                        Ok(sum) if sum.eq_ignore_ascii_case(&line[..64]) => "OK",
                        Ok(_) => "MISMATCH",
                        Err(_) => {
                            scan.skipped += 1;
                            "UNSAFE"
                        }
                    };
                }
            }
        }
        *counts.entry(status).or_default() += 1;
        results.push(json!({"file":name,"status":status}))
    }
    ensure!(!results.is_empty(), "paste a SHA256SUMS manifest");
    Ok(scan.report(json!({"counts":counts,"results":results,"files":results.len(),"bytes":total})))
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
            fs::create_dir_all(p.parent().expect("duplicate prefix and search fixture"))?;
            fs::write(p, "first\r\n  Foo. foo.")?
        }
        fs::write(root.join("binary.go"), "foo.\0")?;
        let mut q =
            Query(json!({"path":root,"glob":"*.go","query":"foo.","case_insensitive":true}));
        let d = search(&q)?;
        assert_eq!(d["files_scanned"], 1);
        assert_eq!(d["matches"].as_array().expect("expected array").len(), 2);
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
    #[cfg(target_os = "linux")]
    #[test]
    fn duplicate_paths_and_unique_sizes() -> Result<()> {
        use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
        let d = tempfile::tempdir()?;
        let root = d.path();
        for name in ["a", "b"] {
            fs::write(root.join(name), b"abc")?
        }
        fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xff")), b"abc")?;
        let unique = root.join("unique");
        fs::write(&unique, b"abcd")?;
        fs::set_permissions(&unique, fs::Permissions::from_mode(0o000))?;
        let result = disk(&Query(json!({"path":root})), true)?;
        assert_eq!(result["potential_bytes"], 3);
        assert_eq!(result["skipped"], 1);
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

#[test]
fn traversal_budgets() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut path = d.path().to_owned();
    for _ in 0..MAX_DEPTH {
        path.push("d");
        std::fs::create_dir(&path)?
    }
    std::fs::write(path.join("beyond"), b"hidden")?;
    let mut scan = Scan::new(d.path());
    assert!(scan.next_file(None).is_none() && scan.truncated);
    let mut scan = Scan::new(d.path());
    scan.remaining = 1;
    assert!(scan.next_file(None).is_none() && scan.truncated);
    let mut scan = Scan::new(d.path());
    scan.deadline = Instant::now();
    assert!(scan.next_file(None).is_none() && scan.truncated);
    Ok(())
}
