//! Embeds the app installer scripts (data/apps/<slug>/*.sh) and the built web interface
//! (../web/dist) into the binary.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    app_scripts(&manifest.join("data/apps"), &out.join("app_scripts.rs"));
    web_assets(&manifest.join("../web/dist"), &out.join("web_assets.rs"));
}

fn app_scripts(dir: &Path, target: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut slugs: Vec<String> = fs::read_dir(dir)
        .expect("data/apps")
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    slugs.sort();
    let mut code = String::from("pub static APP_SCRIPTS: &[(&str, &str, &str, &str)] = &[\n");
    for slug in &slugs {
        let path = dir.join(slug);
        for action in ["install", "uninstall", "reconfigure"] {
            println!("cargo:rerun-if-changed={}", path.join(format!("{action}.sh")).display());
        }
        let p = |action: &str| format!("{:?}", path.join(format!("{action}.sh")).display().to_string());
        writeln!(code, "    ({slug:?}, include_str!({}), include_str!({}), include_str!({})),", p("install"), p("uninstall"), p("reconfigure")).expect("write");
    }
    code.push_str("];\n");
    fs::write(target, code).expect("app_scripts.rs");
}

fn web_assets(dist: &Path, target: &Path) {
    println!("cargo:rerun-if-changed={}", dist.display());
    let mut files = Vec::new();
    if dist.is_dir() {
        collect(dist, dist, &mut files);
    }
    files.sort();
    let mut code = String::from("pub static WEB_ASSETS: &[(&str, &[u8])] = &[\n");
    for (route, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(code, "    ({route:?}, include_bytes!({:?})),", path.display().to_string()).expect("write");
    }
    code.push_str("];\n");
    fs::write(target, code).expect("web_assets.rs");
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, files);
        } else if let Ok(relative) = path.strip_prefix(root) {
            let route = format!("/{}", relative.to_string_lossy().replace('\\', "/"));
            files.push((route, path));
        }
    }
}
