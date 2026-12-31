//! Synchronize a local /downloads directory from the stable signed Arch release.
use anyhow::{bail, Result};
use furros_build_tools::media::mirror;
use std::{env, path::PathBuf};
fn run() -> Result<()> {
    let mut dst = None;
    let mut direct = false;
    let usage = "Usage: sync_iso_mirror DOWNLOADS [--direct]";
    for arg in env::args_os().skip(1) {
        if arg == "--help" || arg == "-h" {
            println!("{usage}\n--direct  Include Windows, migration and the direct ISO links.");
            return Ok(());
        }
        if arg == "--direct" && !direct {
            direct = true;
        } else if dst.is_none() && !arg.to_string_lossy().starts_with('-') {
            dst = Some(PathBuf::from(arg));
        } else {
            bail!("{usage}");
        }
    }
    let Some(path) = dst else {
        bail!("{usage}");
    };
    mirror::stable(&path, direct)
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1)
    }
}
