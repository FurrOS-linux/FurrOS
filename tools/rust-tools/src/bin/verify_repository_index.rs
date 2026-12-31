//! Check staged metadata after the signature checks in repository.sh.
use anyhow::Result;
use std::env;
fn main() -> Result<()> {
    furros_build_tools::repo_index::verify(&env::current_dir()?, env::args().skip(1))?;
    Ok(())
}
