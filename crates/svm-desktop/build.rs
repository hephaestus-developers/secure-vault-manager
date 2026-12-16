//! Embeds the shared desktop resources (SVG icons, translation catalogs) into
//! the binary as a static table, so the GPUI asset source needs no file I/O.
//!
//! The resources live in `resources/` next to this file.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(&path, root, out);
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "svg" && ext != "json" && ext != "ttf" {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .expect("resource below root")
            .to_string_lossy()
            .replace('\\', "/");
        out.push((rel, path.canonicalize().expect("canonical resource path")));
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("resources");
    println!("cargo:rerun-if-changed={}", root.join("icons").display());
    println!("cargo:rerun-if-changed={}", root.join("i18n").display());
    println!("cargo:rerun-if-changed={}", root.join("fonts").display());

    let mut files = Vec::new();
    collect(&root.join("icons"), &root, &mut files);
    collect(&root.join("i18n"), &root, &mut files);
    collect(&root.join("fonts"), &root, &mut files);

    let mut src = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &files {
        src.push_str(&format!(
            "    ({rel:?}, include_bytes!({:?})),\n",
            abs.display().to_string()
        ));
    }
    src.push_str("];\n");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded_resources.rs");
    fs::write(out, src).expect("write embedded resource table");
}
