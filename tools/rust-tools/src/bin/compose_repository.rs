//! Replace signed packages in a verified snapshot and prepare unsigned indexes.
use anyhow::{bail, Context, Result};
use furros_build_tools::repository::compose;
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut pin = None;
    let mut paths = Vec::new();
    let mut options = true;
    while let Some(arg) = args.next() {
        if options && arg == "--" {
            options = false;
            continue;
        }
        if options && matches!(arg.as_str(), "-h" | "--help") {
            println!("Usage: compose_repository BASE UPDATES OUTPUT --fingerprint FINGERPRINT");
            return Ok(());
        }
        if options && arg.starts_with('-') {
            let value = if arg == "--fingerprint" {
                args.next().context("missing fingerprint")?
            } else if let Some(v) = arg.strip_prefix("--fingerprint=") {
                v.to_owned()
            } else {
                bail!("Unknown option {arg}")
            };
            if pin.replace(value).is_some() {
                bail!("Repeated fingerprint")
            }
        } else {
            paths.push(PathBuf::from(arg))
        }
    }
    let [base, updates, output] = paths.as_slice() else {
        bail!("Expected BASE UPDATES OUTPUT")
    };
    compose(
        base,
        updates,
        output,
        &pin.context("--fingerprint is required")?,
    )?;
    println!("Candidate ready. Sign furros.db and furros.files, then run repository.sh stage before publication.");
    Ok(())
}
