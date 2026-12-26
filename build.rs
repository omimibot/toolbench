use std::{env, fs, path::PathBuf, process::Command};

fn main() -> Result<(), String> {
    // The current-thread Tokio runtime runs on the executable's main stack.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/STACK:8388608");
    }

    let version = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg("--version")
        .output()
        .map_err(|e| format!("cannot run rustc --version: {e}"))?;
    if !version.status.success() {
        return Err(format!(
            "rustc --version failed ({}): {}",
            version.status,
            String::from_utf8_lossy(&version.stderr)
        ));
    }
    println!(
        "cargo:rustc-env=RUST_VERSION={}",
        String::from_utf8(version.stdout)
            .map_err(|e| format!("invalid UTF-8 in rustc version: {e}"))?
            .trim()
    );
    let mut generated = String::new();
    for (name, dir, files) in [
        (
            "WEB",
            "web",
            &[
                "index.html",
                "js/api.js",
                "js/app.js",
                "js/core.js",
                "js/registry.js",
                "js/shortcuts.js",
                "js/workspaces/explorers.js",
                "js/workspaces/generic.js",
                "js/workspaces/home.js",
                "js/workspaces/links.js",
                "js/workspaces/memory.js",
                "js/workspaces/rename.js",
                "js/workspaces/share.js",
                "js/workspaces/studio.js",
                "js/workspaces/suite.js",
                "js/workspaces/utilities.js",
                "js/workspaces/vault.js",
                "styles/md3.css",
            ][..],
        ),
        (
            "LAN",
            "assets/lanshare",
            &["index.html", "client.js", "client.css"][..],
        ),
    ] {
        generated.push_str(&format!("pub static {name}: &[Asset] = &[\n"));
        for file in files {
            let path = format!("{dir}/{file}");
            println!("cargo:rerun-if-changed={path}");
            let route = if *file == "index.html" {
                "/".into()
            } else {
                format!("/{file}")
            };
            let mime = match file.rsplit_once('.').map_or("", |(_, ext)| ext) {
                "js" if name == "LAN" => "text/javascript; charset=utf-8",
                "css" if name == "LAN" => "text/css; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "html" => "text/html; charset=utf-8",
                _ => return Err(format!("unsupported asset extension: {path}")),
            };
            generated.push_str(&format!(r#"Asset {{route:{route:?},mime:{mime:?},body:include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/{path}"))}},
"#));
        }
        generated.push_str("];\n");
    }
    let dir = env::var_os("OUT_DIR").ok_or("Cargo did not supply OUT_DIR")?;
    let path = PathBuf::from(dir).join("assets.rs");
    fs::write(&path, generated).map_err(|e| format!("cannot write {}: {e}", path.display()))
}
