//! Stage two signed Arch ISOs for the Windows downloader.
use anyhow::{bail, Context, Result};
use furros_build_tools::{arch::version, media::stage::prepare};
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    const HELP: &str = "Usage: stage_arch_47 (--signed-images DIR | --signed-parts DIR) OUTPUT";
    let mut input = None;
    let mut output = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--signed-images" | "--signed-parts" if input.is_none() => {
                input = Some((
                    PathBuf::from(args.next().context(HELP)?),
                    arg == "--signed-parts",
                ))
            }
            _ if !arg.starts_with('-') && output.is_none() => output = Some(PathBuf::from(arg)),
            _ => bail!("{HELP}"),
        }
    }
    let (src, parts) = input.context(HELP)?;
    let dest = output.context(HELP)?;
    prepare(&src, &dest, parts)?;
    println!(
        "Verified {}. Review {} before approving the downloader manifest.",
        version()?,
        dest.display()
    );
    Ok(())
}
