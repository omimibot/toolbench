use std::{env, path::PathBuf};
pub fn policy_path() -> Option<PathBuf> {
    let var = |k| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = match env::consts::OS {
        "windows" => var("AppData"),
        "macos" => var("HOME").map(|p| p.join("Library/Application Support")),
        _ => var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|p| p.join(".config"))),
    }?;
    Some(base.join("toolbench/memory-policy.json"))
}

pub fn data_dir() -> Option<PathBuf> {
    policy_path()?.parent().map(std::path::Path::to_owned)
}
