pub struct Asset {
    pub route: &'static str,
    pub mime: &'static str,
    pub body: &'static str,
}
include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub fn registry() -> serde_json::Result<serde_json::Value> {
    let js = WEB
        .iter()
        .find(|a| a.route == "/js/registry.js")
        .unwrap()
        .body;
    let array = js
        .split_once("export const workspaces = ")
        .map_or("", |pair| pair.1);
    serde_json::from_str(array.trim().trim_end_matches(';'))
}
