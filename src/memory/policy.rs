use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub enabled: bool,
    pub mode: String,
    pub threshold_percent: f64,
    pub interval_minutes: i64,
    pub poll_seconds: i64,
    pub cooldown_seconds: i64,
    pub trim_processes: bool,
    pub drop_caches: bool,
    pub drop_caches_level: i64,
    pub clean_temp: bool,
    pub temp_min_age_minutes: i64,
    pub exclude_processes: Vec<String>,
}
impl Default for Policy {
    fn default() -> Self {
        let names = if cfg!(windows) {
            "System Registry smss.exe csrss.exe wininit.exe services.exe lsass.exe dwm.exe explorer.exe toolbench.exe"
        } else {
            "systemd init toolbench"
        };
        Self {
            enabled: false,
            mode: "threshold".into(),
            threshold_percent: 80.,
            interval_minutes: 30,
            poll_seconds: 15,
            cooldown_seconds: 120,
            trim_processes: cfg!(windows),
            drop_caches: false,
            drop_caches_level: 1,
            clean_temp: false,
            temp_min_age_minutes: 60,
            exclude_processes: names.split_whitespace().map(String::from).collect(),
        }
    }
}
fn bounds(level: i64, age: i64) -> Result<(), String> {
    if !(1..=3).contains(&level) {
        return Err("drop_caches_level must be 1, 2, or 3".into());
    }
    if !(5..=43200).contains(&age) {
        return Err("temp_min_age_minutes must be between 5 and 43200".into());
    }
    Ok(())
}
impl Policy {
    pub fn load(path: Option<&Path>) -> Self {
        path.and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .and_then(|p| p.validated().ok())
            .unwrap_or_default()
    }
    pub(super) fn save(&self, path: &Path) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(self).map_err(|_| "invalid policy")?;
        crate::platform::atomic_write::write(path, &data)
            .map_err(|_| "could not save memory policy".into())
    }
    pub fn validated(mut self) -> Result<Self, String> {
        if self.mode.is_empty() {
            self.mode = "threshold".into()
        }
        if !matches!(self.mode.as_str(), "threshold" | "interval" | "both") {
            return Err(format!(
                "invalid mode {:?}: expected threshold, interval, or both",
                self.mode
            ));
        }
        if !(50.0..=95.0).contains(&self.threshold_percent) {
            return Err("threshold_percent must be between 50 and 95".into());
        }
        for (name, n, min, max) in [
            ("interval_minutes", self.interval_minutes, 1, 1440),
            ("poll_seconds", self.poll_seconds, 5, 300),
            ("cooldown_seconds", self.cooldown_seconds, 15, 3600),
        ] {
            if !(min..=max).contains(&n) {
                return Err(format!("{name} must be between {min} and {max}"));
            }
        }
        if self.drop_caches_level == 0 {
            self.drop_caches_level = 1
        }
        if self.temp_min_age_minutes == 0 {
            self.temp_min_age_minutes = 60
        }
        bounds(self.drop_caches_level, self.temp_min_age_minutes)?;
        let mut seen = HashSet::new();
        self.exclude_processes = self
            .exclude_processes
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase()))
            .map(String::from)
            .collect();
        Ok(self)
    }
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CleanRequest {
    pub dry_run: bool,
    pub trim_processes: Option<bool>,
    pub drop_caches: Option<bool>,
    pub drop_caches_level: Option<i64>,
    pub clean_temp: Option<bool>,
    pub temp_min_age_minutes: Option<i64>,
    pub exclude_processes: Vec<String>,
}
impl CleanRequest {
    pub fn validate(&self) -> Result<(), String> {
        bounds(
            self.drop_caches_level.unwrap_or(1),
            self.temp_min_age_minutes.unwrap_or(60),
        )
    }
}
