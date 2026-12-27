//! Embeds the Python worker (sources, lock file, models.json) so that one executable can install it.
//! Falls back to `assets/models.fallback.json` when the worker is not in the tree.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn collect(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            let skip = name.starts_with('.')
                || [
                    "__pycache__",
                    "tests",
                    "testdata",
                    "node_modules",
                    "bench",
                    "out",
                    "models",
                    "dist",
                    "build",
                ]
                .contains(&name.as_str())
                || name.ends_with(".egg-info");
            if !skip {
                collect(&path, base, out)
            }
        } else {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let small = e.metadata().map(|m| m.len() < 4 << 20).unwrap_or(false);
            let wanted = small
                && ["py", "toml", "json", "lock", "yaml", "yml", "txt"].contains(&ext)
                || name == ".python-version"
                || name == "README.md";
            if wanted && let Ok(rel) = path.strip_prefix(base) {
                out.push((rel.to_string_lossy().replace('\\', "/"), path.clone()))
            }
        }
    }
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets this"));
    let worker = root.join("../../workers/ml");
    let fallback = root.join("assets/models.fallback.json");
    println!("cargo:rerun-if-changed={}", worker.display());
    println!("cargo:rerun-if-changed={}", fallback.display());
    println!("cargo:rerun-if-changed=build.rs");
    let mut files = Vec::new();
    collect(&worker, &worker, &mut files);
    files.sort();
    let models = worker.join("models.json");
    let models = if models.is_file() { models } else { fallback };
    let mut code = format!(
        "pub static MODELS_JSON: &str = include_str!({:?});\npub static WORKER_FILES: &[(&str, &[u8])] = &[\n",
        models.display().to_string()
    );
    for (rel, path) in &files {
        code += &format!("    ({rel:?}, include_bytes!({:?})),\n", path.display().to_string())
    }
    code += "];\n";
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets this")).join("embedded.rs");
    fs::write(out, code).expect("write embedded.rs");
}
