//! Check edition inventories or freeze paired repositories into deterministic release inputs.
use anyhow::{bail, Result};
use furros_build_tools::{arch, inputs};
use std::{env, path::Path};
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice(){
        [flag] if flag=="--help" || flag=="-h"=>println!("Usage: arch_release LITE OFFLINE OUTPUT | --validate MANIFEST | --check-names EDITION DIRECTORY | --unpack-draft EDITION ARCHIVE SHA256 DIRECTORY"),
        [flag,path] if flag=="--validate"=>arch::validate(&inputs::read_manifest(Path::new(path))?)?,
        [flag,edition,path,hash,out] if flag=="--unpack-draft"=>inputs::unpack_draft(Path::new(path),edition,hash,Path::new(out))?,
        [flag,edition,path] if flag=="--check-names"=>{
            let names=arch::filenames(Path::new(path),false)?;
            arch::check_names(edition,names.iter().map(String::as_str))?;
        }
        [lite,offline,out] if !lite.starts_with('-')=>arch::stage(Path::new(lite),Path::new(offline),Path::new(out))?,
        _=>bail!("Expected LITE OFFLINE OUTPUT or a validation mode. See --help.")
    }
    Ok(())
}
