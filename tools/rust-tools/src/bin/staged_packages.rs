use anyhow::{bail, Result};
use furros_build_tools::{
    archives::verify_revisions,
    checkout,
    staged::{manifests, prepare, split_files},
};
use std::{env, path::Path};
fn main() -> Result<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if let [mode, urls @ ..] = a.as_slice() {
        if mode == "--mirrorlist" {
            print!("{}", furros_build_tools::repo_urls::mirrorlist_text(urls)?);
            return Ok(());
        }
    }
    if let [mode, old, new] = a.as_slice() {
        if mode == "--verify-revisions" {
            return verify_revisions(Path::new(old), Path::new(new));
        }
    }
    let defs = manifests(&checkout().join("packages/staged"))?;
    match a.as_slice() {
        [mode] if mode == "--list" => {
            for (name, pkg) in defs { println!("{name}\t{}-{}", pkg.pkgver, pkg.pkgrel); }
        }
        [mode, root] if mode == "--validate" => {
            for (name, paths) in split_files(Path::new(root), &defs)? {
                println!("{name}\t{}", paths.len());
            }
        }
        [mode, root, out] if mode == "--prepare" => prepare(Path::new(root), Path::new(out), &defs)?,
        _ => bail!("Usage: staged_packages --mirrorlist HTTPS_URL... | --list | --validate AIROOTFS | --prepare AIROOTFS PLAN_DIR | --verify-revisions PREVIOUS_REPO NEW_REPO"),
    }
    Ok(())
}
