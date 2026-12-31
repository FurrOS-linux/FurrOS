//! Offline checks only. The Windows signature must be verified before producing the EXE digest.
use anyhow::{bail, ensure, Context, Result};
use furros_build_tools::{
    arch::version,
    media::draft::{run, Export},
};
use std::{env, path::Path};
fn main() -> Result<()> {
    const HELP:&str="Usage: verify_arch_draft ASSETS --arch-inputs JSON --exe-sha256 HASH [--draft JSON --commit SHA [--write-seal OUTPUT | --check-seal]]";
    let (mut dir, mut inputs, mut exe, mut draft, mut commit, mut output) =
        (None, None, None, None, None, None);
    let mut sealed = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--arch-inputs" if inputs.is_none() => inputs = Some(args.next().context(HELP)?),
            "--exe-sha256" if exe.is_none() => exe = Some(args.next().context(HELP)?),
            "--draft" if draft.is_none() => draft = Some(args.next().context(HELP)?),
            "--commit" if commit.is_none() => commit = Some(args.next().context(HELP)?),
            "--write-seal" if output.is_none() && !sealed => {
                output = Some(args.next().context(HELP)?)
            }
            "--check-seal" if !sealed && output.is_none() => sealed = true,
            _ if !arg.starts_with('-') && dir.is_none() => dir = Some(arg),
            _ => bail!("{HELP}"),
        }
    }
    ensure!(
        draft.is_some() == commit.is_some() && (!(sealed || output.is_some()) || draft.is_some()),
        "{HELP}"
    );
    let export = draft
        .as_deref()
        .zip(commit.as_deref())
        .map(|(p, c)| Export {
            path: Path::new(p),
            commit: c,
            output: output.as_deref().map(Path::new),
        });
    let count = run(
        Path::new(&dir.context(HELP)?),
        Path::new(&inputs.context(HELP)?),
        &exe.context(HELP)?,
        sealed,
        export,
    )?;
    println!(
        "v{}: {count} verified files. No changes were made to GitHub.",
        version()?
    );
    Ok(())
}
