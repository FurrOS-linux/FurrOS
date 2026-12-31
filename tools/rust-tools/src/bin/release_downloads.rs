//! Offline verification of split ISO files and generation of release download links.
use anyhow::{bail, Context, Result};
use furros_build_tools::{checkout, media::table};
use std::{env, fs, path::PathBuf};
fn main() -> Result<()> {
    let mut a = env::args().skip(1);
    let mut dir = None;
    let mut key = None;
    let mut preview = false;
    let mut tag = None;
    while let Some(v) = a.next() {
        match v.as_str() {
            "--keyring" => {
                key = Some(PathBuf::from(
                    a.next().context("--keyring requires a path")?,
                ))
            }
            "--preview" => preview = true,
            "--tag" => tag = Some(a.next().context("--tag requires a value")?),
            "--help" | "-h" => {
                println!(
                    "Usage: release_downloads DIRECTORY --keyring KEYRING [--preview] [--tag TAG]"
                );
                return Ok(());
            }
            _ if v.starts_with('-') => bail!("Unknown argument {v}"),
            _ if dir.is_none() => dir = Some(PathBuf::from(v)),
            _ => bail!("Unexpected argument {v}"),
        }
    }
    println!(
        "{}",
        table(
            &dir.context("directory required")?,
            fs::read_to_string(checkout().join("VERSION"))?.trim(),
            &key.context("--keyring required")?.canonicalize()?,
            preview,
            tag.as_deref()
        )?
    );
    Ok(())
}
