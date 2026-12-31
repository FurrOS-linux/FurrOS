//! Check and optionally stage the CachyOS kernel and matching headers.
use anyhow::{bail, Context, Result};
use furros_build_tools::{
    cachyos::{stage, validate},
    checkout,
};
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    let mut a = env::args().skip(1);
    let mut dir = None;
    let mut dst = None;
    while let Some(v) = a.next() {
        match v.as_str() {
            "--stage" => dst = Some(PathBuf::from(a.next().context("--stage requires path")?)),
            "-h" | "--help" => {
                println!("Usage: cachyos_packages DIRECTORY [--stage DIRECTORY]");
                return Ok(());
            }
            _ if v.starts_with('-') => bail!("Unknown argument {v}"),
            _ if dir.is_none() => dir = Some(PathBuf::from(v)),
            _ => bail!("Unexpected argument {v}"),
        }
    }
    let dir = dir.context("directory required")?;
    let result = if let Some(dst) = dst {
        stage(&checkout(), &dir, &dst)
    } else {
        validate(&checkout(), &dir)
    };
    result.context("Build the kernel and headers with kernel/linux-cachyos/PKGBUILD first.")
}
