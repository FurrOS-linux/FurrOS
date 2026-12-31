// The payload verifier computes the same identity from the reviewed checkout.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn collect(path: &Path, sources: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for child in path.read_dir().unwrap() {
            collect(&child.unwrap().path(), sources);
        }
    } else {
        sources.push(path.to_owned());
    }
}

pub fn source_id() {
    let mut files = Vec::new();
    let additional = std::fs::read_to_string("native-inputs").unwrap();
    for path in [
        "build.rs",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "native-inputs",
    ]
    .into_iter()
    .chain(additional.lines())
    {
        println!("cargo:rerun-if-changed={path}");
        collect(Path::new(path), &mut files);
    }
    files.sort_by_key(|p| p.to_string_lossy().replace('\\', "/"));
    let mut hash = Sha256::new();
    for file in files {
        let input = std::fs::read_to_string(&file)
            .unwrap()
            .replace("\r\n", "\n");
        hash.update(file.to_string_lossy().replace('\\', "/"));
        hash.update([0]);
        hash.update(input);
        hash.update([0]);
    }
    println!("cargo:rustc-env=FURROS_NATIVE_SOURCE={:x}", hash.finalize());
}
