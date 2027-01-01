//! Update the mirror status page for the public Beta 5 images.
use anyhow::{bail, Context, Result};
use furros_build_tools::mirror_check::images;
use std::{env, path::PathBuf};
const USAGE: &str = "Usage: mirror_status DIRECTORY [--manifest VERIFIED_SAMPLES]";
fn run() -> Result<()> {
    let mut manifest = None;
    let mut folder = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return Ok(());
        }
        if arg == "--manifest" && manifest.is_none() {
            manifest = Some(PathBuf::from(args.next().context(USAGE)?))
        } else if !arg.to_string_lossy().starts_with('-') && folder.is_none() {
            folder = Some(PathBuf::from(arg))
        } else {
            bail!(USAGE)
        }
    }
    images::update(
        &folder.context(USAGE)?,
        &manifest.unwrap_or_else(images::default_manifest),
    )
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1)
    }
}
