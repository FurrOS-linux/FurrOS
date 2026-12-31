//! Prepare unsigned ISO parts for release signing.
use anyhow::{Context, Result};
use furros_build_tools::media::stage::build_parts;
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let output = args
        .next()
        .context("Usage: build_parts DESTINATION ISO...")?;
    if output == "--help" || output == "-h" {
        println!("Usage: build_parts DESTINATION ISO...");
        return Ok(());
    }
    build_parts(
        &PathBuf::from(output),
        &args.map(PathBuf::from).collect::<Vec<_>>(),
    )
}
