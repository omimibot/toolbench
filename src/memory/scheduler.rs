use super::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use tokio::sync::Notify;

#[derive(Default, Serialize)]
struct Stats {
    running: bool,
    total_runs: u64,
    auto_runs: u64,
    total_reclaimed_bytes: u64,
    total_temp_freed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_run_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_auto_run_at: Option<String>,
    cooldown_remaining_sec: u64,
}
struct State {
    policy: Policy,
    stats: Stats,
    last_interval: Instant,
    last_auto: Option<Instant>,
    samples: VecDeque<Value>,
    history: VecDeque<Value>,
    id: u64,
}
impl State {
    fn sample(&mut self, s: &Snapshot) {
        self.samples.push_back(json!({
            "timestamp": s.timestamp,
            "used_percent": s.used_percent,
            "available_bytes": s.available_bytes,
            "process_rss_bytes": s.process_rss_bytes
        }));
        if self.samples.len() > 60 {
            self.samples.pop_front();
        }
    }
    fn cooldown(&self, now: Instant) -> u64 {
        self.last_auto
            .and_then(|last| {
                Duration::from_secs(self.policy.cooldown_seconds as u64)
                    .checked_sub(now.saturating_duration_since(last))
            })
            .filter(|d| !d.is_zero())
            .map_or(0, |d| d.as_secs() + 1)
    }
}
pub struct Manager {
    state: Mutex<State>,
    ops: Box<dyn Ops + Send + Sync>,
    path: Option<PathBuf>,
    clean_lock: Mutex<()>,
    wake: Notify,
}
impl Manager {
    pub fn new(policy: Policy, path: Option<PathBuf>) -> Self {
        Self {
            state: Mutex::new(State {
                policy: policy.validated().unwrap_or_default(),
                stats: Stats::default(),
                last_interval: Instant::now(),
                last_auto: None,
                samples: VecDeque::new(),
                history: VecDeque::new(),
                id: 0,
            }),
            ops: Box::new(Native),
            path,
            clean_lock: Mutex::new(()),
            wake: Notify::new(),
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn update(&self, patch: Value) -> Result<(), String> {
        let mut st = self.state();
        let mut merged = json!(st.policy);
        for (k, v) in patch
            .as_object()
            .ok_or("invalid or oversized JSON request")?
        {
            merged[k] = v.clone()
        }
        let p = serde_json::from_value::<Policy>(merged)
            .map_err(|_| "invalid or oversized JSON request")?
            .validated()?;
        if let Some(path) = &self.path {
            // Publish only after the temporary file has replaced the old policy.
            p.save(path)?;
        }
        if p.enabled && !st.policy.enabled {
            st.last_interval = Instant::now()
        }
        st.policy = p;
        self.wake.notify_one();
        Ok(())
    }
    pub async fn monitor(self: Arc<Self>) {
        let (_stop, rx) = tokio::sync::watch::channel(false);
        self.monitor_until(rx).await;
    }
    pub(crate) async fn monitor_until(
        self: Arc<Self>,
        mut stop: tokio::sync::watch::Receiver<bool>,
    ) {
        {
            let mut st = self.state();
            if st.stats.running {
                return;
            }
            st.stats.running = true;
            st.last_interval = Instant::now();
        }
        struct Running(Arc<Manager>);
        impl Drop for Running {
            fn drop(&mut self) {
                self.0.state().stats.running = false;
            }
        }
        let _running = Running(self.clone());
        // Finish any in-flight blocking tick before releasing the running guard.
        while !*stop.borrow() && stop.has_changed().is_ok() {
            let mgr = self.clone();
            let _ = tokio::task::spawn_blocking(move || mgr.tick(Instant::now())).await;
            let delay = Duration::from_secs(self.state().policy.poll_seconds as u64);
            tokio::select! {
                _ = stop.changed() => break,
                _ = tokio::time::sleep(delay) => {},
                _ = self.wake.notified() => {},
            }
        }
    }
    fn tick(&self, now: Instant) {
        let snap = self.ops.snapshot();
        let mut st = self.state();
        st.sample(&snap);
        let p = &st.policy;
        if !p.enabled || st.cooldown(now) > 0 {
            return;
        }
        let trigger = if p.mode != "interval"
            && snap.total_bytes > 0
            && snap.used_percent >= p.threshold_percent
        {
            "threshold"
        } else if p.mode != "threshold"
            && now.duration_since(st.last_interval).as_secs() >= p.interval_minutes as u64 * 60
        {
            "interval"
        } else {
            return;
        };
        drop(st);
        self.run(trigger, CleanRequest::default(), now);
    }
    pub fn status(&self) -> Value {
        let snap = self.ops.snapshot();
        let mut st = self.state();
        st.sample(&snap);
        st.stats.cooldown_remaining_sec = st.cooldown(Instant::now());
        json!({
            "snapshot": snap,
            "stats": st.stats,
            "policy": st.policy,
            "samples": st.samples,
            "history": st.history
        })
    }
    pub fn clean(&self, trigger: &str, r: CleanRequest) -> Value {
        self.run(trigger, r, Instant::now())
    }
    fn run(&self, trigger: &str, r: CleanRequest, now: Instant) -> Value {
        let _guard = self.clean_lock.lock().unwrap_or_else(|e| e.into_inner());
        let start = Instant::now();
        let stamp = timestamp();
        let p = self.state().policy.clone();
        let dry = r.dry_run;
        let trigger = if dry && trigger == "manual" {
            "dry_run"
        } else {
            trigger
        };
        let before = self.ops.snapshot();
        let suffix = if dry { " (preview)" } else { "" };
        let mut actions = vec![format!("runtime_gc{suffix}")];
        let mut notes = vec![];
        if !dry {
            if let Err(e) = self.ops.trim_self() {
                notes.push(e);
                actions.clear();
            }
        }
        let (mut trimmed, mut skipped, mut dropped, mut files, mut freed) = (0, 0, false, 0, 0);
        if r.trim_processes.unwrap_or(p.trim_processes) {
            let exclude = if r.exclude_processes.is_empty() {
                &p.exclude_processes
            } else {
                &r.exclude_processes
            };
            let (t, s, note) = self.ops.trim(exclude, dry);
            (trimmed, skipped) = (t, s);
            if t > 0 || dry {
                actions.push(format!("trim_processes{suffix}"))
            }
            notes.push(note);
        }
        if r.drop_caches.unwrap_or(p.drop_caches) {
            let level = r
                .drop_caches_level
                .filter(|l| (1..=3).contains(l))
                .unwrap_or(p.drop_caches_level);
            let (ok, note) = self.ops.drop_caches(level, dry);
            dropped = ok;
            if ok {
                actions.push(format!("drop_caches({level})"))
            } else if dry {
                actions.push(format!("drop_caches({level}, preview)"))
            }
            notes.push(note);
        }
        if r.clean_temp.unwrap_or(p.clean_temp) {
            let age = r
                .temp_min_age_minutes
                .filter(|n| (5..=43200).contains(n))
                .unwrap_or(p.temp_min_age_minutes);
            let (n, b, note) = clean_temp(&self.ops.temp_dir(), age, dry);
            (files, freed) = (n, b);
            actions.push(format!("clean_temp{suffix}"));
            notes.push(note)
        }
        if !dry {
            self.ops.settle()
        }
        let after = self.ops.snapshot();
        let reclaimed = if dry {
            0
        } else {
            after.available_bytes.saturating_sub(before.available_bytes)
        };
        let mut st = self.state();
        st.sample(&after);
        st.id += 1;
        let mut result = json!({
            "id": st.id,
            "timestamp": stamp,
            "trigger": trigger,
            "dry_run": dry,
            "duration_ms": start.elapsed().as_millis(),
            "before_used_percent": before.used_percent,
            "after_used_percent": after.used_percent,
            "before_available_bytes": before.available_bytes,
            "after_available_bytes": after.available_bytes,
            "reclaimed_bytes": reclaimed,
            "process_rss_delta_bytes": after.process_rss_bytes as i64-before.process_rss_bytes as i64,
            "processes_trimmed": trimmed,
            "processes_skipped": skipped,
            "temp_files_removed": files,
            "temp_freed_bytes": freed,
            "caches_dropped": dropped,
            "actions": actions
        });
        if dry {
            // Keep legacy eligibility counts for the desktop history view.
            result["preview"] = json!({"eligible_processes":trimmed,"eligible_temp_files":files,"eligible_temp_bytes":freed});
        }
        notes.retain(|n| !n.is_empty());
        if !notes.is_empty() {
            result["notes"] = json!(notes)
        }
        if !dry {
            st.stats.total_runs += 1;
            st.stats.total_reclaimed_bytes += reclaimed;
            st.stats.total_temp_freed_bytes += freed;
            if matches!(trigger, "threshold" | "interval") {
                st.stats.auto_runs += 1;
                st.last_auto = Some(now);
                st.stats.last_auto_run_at = Some(stamp.clone());
                if trigger == "interval" {
                    st.last_interval = now
                }
            }
            st.stats.last_run_at = Some(stamp);
        }
        st.history.push_front(result.clone());
        st.history.truncate(50);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(f64);
    impl Ops for Fake {
        fn snapshot(&self) -> Snapshot {
            Snapshot {
                total_bytes: 100,
                used_percent: self.0,
                ..Default::default()
            }
        }
        fn trim(&self, _: &[String], dry: bool) -> (usize, usize, String) {
            assert!(dry);
            (5, 2, String::new())
        }
        fn drop_caches(&self, level: i64, dry: bool) -> (bool, String) {
            assert!(dry);
            assert_eq!(level, 3);
            (false, "preview".into())
        }
    }
    fn manager(mode: &str, used: f64) -> Manager {
        let mut m = Manager::new(
            Policy {
                enabled: true,
                mode: mode.into(),
                interval_minutes: 1,
                trim_processes: false,
                ..Default::default()
            },
            None,
        );
        m.ops = Box::new(Fake(used));
        m
    }
    #[test]
    fn threshold_and_cooldown() {
        let m = manager("threshold", 80.);
        let t = Instant::now();
        m.tick(t);
        m.tick(t + Duration::from_secs(119));
        assert_eq!(m.state().stats.auto_runs, 1);
        m.tick(t + Duration::from_secs(120));
        assert_eq!(m.state().stats.auto_runs, 2);
        m.update(json!({"enabled":false}))
            .expect("threshold and cooldown fixture");
        m.tick(t + Duration::from_secs(300));
        assert_eq!(m.state().stats.auto_runs, 2)
    }
    #[test]
    fn interval_and_priority() {
        for (mode, used, trigger) in [
            ("interval", 95., "interval"),
            ("both", 30., "interval"),
            ("both", 90., "threshold"),
        ] {
            let m = manager(mode, used);
            let t = m.state().last_interval;
            if trigger == "interval" {
                m.tick(t + Duration::from_secs(59));
                assert!(m.state().history.is_empty())
            }
            m.tick(t + Duration::from_secs(60));
            assert_eq!(m.state().history[0]["trigger"], trigger);
        }
    }
    #[test]
    fn preview_and_bounded_history() {
        let m = manager("both", 90.);
        for _ in 0..65 {
            let r = m.clean(
                "manual",
                CleanRequest {
                    dry_run: true,
                    trim_processes: Some(true),
                    drop_caches: Some(true),
                    drop_caches_level: Some(3),
                    ..Default::default()
                },
            );
            assert_eq!(r["trigger"], "dry_run");
            assert_eq!(r["processes_trimmed"], 5);
            assert_eq!(r["actions"][2], "drop_caches(3, preview)");
        }
        let st = m.status();
        assert_eq!(st["stats"]["total_runs"], 0);
        assert_eq!(st["history"].as_array().expect("expected array").len(), 50);
        assert_eq!(st["history"][49]["id"], 16);
        assert_eq!(st["samples"].as_array().expect("expected array").len(), 60);
    }
    #[test]
    fn go_fixture_and_atomic_replace() {
        let go = Path::new("tests/fixtures/memory-policy.json");
        let p = Policy::load(Some(go));
        assert_eq!(p.threshold_percent, 82.5);
        assert_eq!(p.mode, "both");
        let dir = tempfile::tempdir().expect("create test directory");
        let file = dir.path().join("private/memory-policy.json");
        let m = Manager::new(p, Some(file.clone()));
        m.update(json!({})).expect("policy round trip");
        assert_eq!(
            fs::read(&file).expect("policy round trip"),
            fs::read(go).expect("policy round trip")
        );
        m.update(json!({"exclude_processes":[" foo ","FOO","","bar"]}))
            .expect("policy round trip");
        assert_eq!(Policy::load(Some(&file)).exclude_processes, ["foo", "bar"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                file.metadata()
                    .expect("policy round trip")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                file.parent()
                    .expect("policy round trip")
                    .metadata()
                    .expect("policy round trip")
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }
    #[test]
    fn invalid_initial_policy_disables_automatic_cleanup() {
        let m = Manager::new(
            Policy {
                enabled: true,
                interval_minutes: i64::MAX,
                ..Default::default()
            },
            None,
        );
        let st = m.state();
        assert!(!st.policy.enabled);
        assert_eq!(
            st.policy.interval_minutes,
            Policy::default().interval_minutes
        );
    }
    #[test]
    fn invalid_updates_do_not_publish() {
        let m = manager("threshold", 95.);
        for patch in [
            json!({"poll_seconds":4}),
            json!({"mode":"invalid"}),
            json!({"threshold_percent":96}),
            json!({"cooldown_seconds":14}),
            json!({"interval_minutes":0}),
            json!({"drop_caches_level":4}),
            json!({"temp_min_age_minutes":1}),
            json!({"unknown":true}),
        ] {
            assert!(m.update(patch).is_err());
        }
        assert_eq!(m.state().policy.threshold_percent, 80.);
        let d = tempfile::tempdir().expect("create test directory");
        let m = Manager::new(Policy::default(), Some(d.path().to_owned()));
        assert!(m.update(json!({"enabled":true})).is_err());
        assert!(!m.state().policy.enabled)
    }
    #[tokio::test]
    async fn monitor_wakes_and_stops() {
        let m = Arc::new(manager("threshold", 5.));
        let (stop, rx) = tokio::sync::watch::channel(false);
        let handle = tokio::spawn(m.clone().monitor_until(rx));
        for expected in [1, 2] {
            tokio::time::timeout(Duration::from_secs(3), async {
                while m.state().samples.len() < expected {
                    tokio::task::yield_now().await
                }
            })
            .await
            .expect("async test operation");
            assert!(m.state().stats.running);
            if expected == 1 {
                m.update(json!({"enabled":false}))
                    .expect("monitor wakes and stops fixture")
            }
        }
        stop.send(true).expect("monitor wakes and stops fixture");
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("async test operation")
            .expect("monitor wakes and stops fixture");
        assert!(!m.state().stats.running)
    }
}
