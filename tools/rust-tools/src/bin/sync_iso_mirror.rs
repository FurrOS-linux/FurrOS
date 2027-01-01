//! Synchronize signed Arch media. Default to the stable channel.
use anyhow::{bail, Result};
use furros_build_tools::media::mirror;
use std::{env, path::PathBuf};
fn run() -> Result<()> {
    let mut dst = None;
    let mut direct = false;
    let mut beta5 = false;
    let mut latest = false;
    let usage = "Usage: sync_iso_mirror DOWNLOADS [--direct] [--beta5 | --latest]";
    for arg in env::args_os().skip(1) {
        if arg == "--help" || arg == "-h" {
            println!("{usage}\n--direct  Include Windows, migration and direct ISO links.\n--beta5   Sync only the versioned Beta 5 links, including prereleases.\n--latest  Publish Beta 5 as the main download only if it is GitHub Latest. Implies --direct.");
            return Ok(());
        }
        if arg == "--direct" && !direct {
            direct = true;
        } else if arg == "--beta5" && !beta5 && !latest {
            beta5 = true;
        } else if arg == "--latest" && !latest && !beta5 {
            latest = true;
        } else if dst.is_none() && !arg.to_string_lossy().starts_with('-') {
            dst = Some(PathBuf::from(arg));
        } else {
            bail!("{usage}");
        }
    }
    let Some(path) = dst else {
        bail!("{usage}");
    };
    if latest {
        mirror::latest(&path)
    } else if beta5 {
        mirror::beta5(&path, direct)
    } else {
        mirror::stable(&path, direct)
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1)
    }
}
