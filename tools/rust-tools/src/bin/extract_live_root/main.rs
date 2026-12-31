use anyhow::{bail, Context, Result};
use furros_build_tools::extract::inspect;
use std::{env, path::Path};
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = "Usage: extract_live_root IMAGE.iso EMPTY_DIRECTORY LIVE_PATH ...";
    match args.as_slice() {
        [h] if h == "--help" || h == "-h" => println!("{usage}"),
        [iso, dir, paths @ ..] => {
            inspect(Path::new(iso), Path::new(dir), paths).context("Checking Live filesystem")?
        }
        _ => bail!("{usage}"),
    }
    Ok(())
}
