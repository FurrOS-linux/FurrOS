use anyhow::{bail, Result};
use furros_build_tools::{apt, feeds};
use std::env;
const USAGE:&str="update_feeds --verify-ubuntu DIRECTORY | --verify-ubuntu-46 DIRECTORY | --verify-arch-46 DIRECTORY | ARCH46 UBUNTU46 DESTINATION";

fn main() -> Result<()> {
    let values: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = values.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--verify-ubuntu", path] => apt::verify(path.as_ref()),
        ["--verify-ubuntu-46", path] => feeds::verify_ubuntu(path.as_ref()),
        ["--verify-arch-46", path] => feeds::verify_arch(path.as_ref()),
        [arch, ubuntu, dest] if !args.iter().any(|arg| arg.starts_with('-')) => {
            feeds::stage(arch.as_ref(), ubuntu.as_ref(), dest.as_ref())
        }
        ["-h" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}
