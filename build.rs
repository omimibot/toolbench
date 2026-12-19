use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    // The current-thread Tokio runtime runs on the executable's main stack.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/STACK:8388608");
    }

    let version = Command::new(env::var_os("RUSTC").unwrap())
        .arg("--version")
        .output()
        .unwrap();
    println!(
        "cargo:rustc-env=RUST_VERSION={}",
        String::from_utf8(version.stdout).unwrap().trim()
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
            let mime = match file.rsplit('.').next().unwrap() {
                "js" if name == "LAN" => "text/javascript; charset=utf-8",
                "css" if name == "LAN" => "text/css; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "html" => "text/html; charset=utf-8",
                _ => unreachable!(),
            };
            generated.push_str(&format!(r#"Asset {{route:{route:?},mime:{mime:?},body:include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/{path}"))}},
"#));
        }
        generated.push_str("];\n");
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("assets.rs"),
        generated,
    )
    .unwrap();
}
