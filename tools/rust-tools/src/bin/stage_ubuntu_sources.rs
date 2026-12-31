//! Write system mirror lists or the separate historical 4.6 channel.
use anyhow::{bail, Result};
use furros_build_tools::ubuntu_sources;
use std::{env, path::Path};
fn main() -> Result<()> {
    let usage = "Usage: stage_ubuntu_sources (--system | --write-apt) LIVE_ROOT";
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode, root] if mode == "--system" => ubuntu_sources::system(Path::new(root)),
        [mode, root] if mode == "--write-apt" => ubuntu_sources::legacy(Path::new(root)),
        [h] if h == "-h" || h == "--help" => {
            println!("{usage}");
            Ok(())
        }
        _ => bail!("{usage}"),
    }
}
