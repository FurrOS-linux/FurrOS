//! Fetch pinned repositories or select only development dependencies.
use anyhow::{bail, ensure, Context, Result};
use furros_build_tools::{inputs, legacy_feeds};
use std::{env, path::Path};

const USAGE:&str="arch_build_inputs {lite|offline|drivers|ubuntu} DESTINATION [--cache DIRECTORY] [--refresh | --release-47 [--external-only]]\narch_build_inputs --rust-source-prefix";

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--rust-source-prefix"] {
        println!("{}", legacy_feeds::rust_source_prefix()?);
        return Ok(());
    }
    let mut args = args.iter().map(String::as_str);
    let mut names = vec![];
    let mut cache = None;
    let (mut current, mut external, mut refresh) = (false, false, false);
    while let Some(arg) = args.next() {
        match arg {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--" => {
                names.extend(args);
                break;
            }
            "--release-47" => current = true,
            "--external-only" => external = true,
            "--refresh" => refresh = true,
            "--cache" => {
                cache = Some(Path::new(
                    args.next()
                        .filter(|v| !v.starts_with('-'))
                        .context("Missing --cache directory")?,
                ))
            }
            s if s.starts_with("--cache=") && s.len() > 8 => cache = Some(Path::new(&s[8..])),
            s if s.starts_with('-') => bail!("Unknown argument {s}: {USAGE}"),
            s => names.push(s),
        }
    }
    let [edition, dest] = names.as_slice() else {
        bail!("{USAGE}")
    };
    let dest = Path::new(dest);
    ensure!(
        !external || current,
        "--external-only requires --release-47"
    );
    if current {
        ensure!(!refresh, "--release-47 cannot be combined with --refresh");
        inputs::prepare_47(edition, dest, cache, external)
    } else if refresh {
        ensure!(cache.is_none(), "--refresh cannot use a local cache");
        legacy_feeds::refresh(edition, dest)
    } else {
        legacy_feeds::prepare(edition, dest, cache)
    }
}
