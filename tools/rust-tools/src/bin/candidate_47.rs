//! Offline candidate inventory only. No signing, publication, or channel changes.
use anyhow::{bail, Context, Result};
use furros_build_tools::{
    digest,
    media::{images, keyring, plan},
    regular,
};
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::BTreeSet, env, fs, path::Path};
fn check_images(root: &Path) -> Result<Value> {
    let names = images()?;
    let expected: BTreeSet<_> = names
        .iter()
        .flat_map(|x| [x.to_string(), format!("{x}.sha256")])
        .collect();
    let actual = fs::read_dir(root)?
        .map(|p| {
            p?.file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Non-UTF8 file name"))
        })
        .collect::<Result<BTreeSet<String>>>()?;
    if actual != expected {
        bail!("Expected exactly two Arch 4.7 images and their SHA-256 files")
    };
    let mut result = serde_json::Map::new();
    for name in &names {
        let image = root.join(name);
        let checksum = root.join(format!("{name}.sha256"));
        for p in [&image, &checksum] {
            regular(p)?;
            if p.metadata()?.len() == 0 {
                bail!("Invalid candidate file: {}", p.display())
            }
        }
        if checksum.metadata()?.len() > 512 {
            bail!("Oversized checksum")
        };
        let line = fs::read_to_string(checksum)?.replace("\r\n", "\n");
        let re = Regex::new(&format!(
            r"\A([0-9a-f]{{64}}) [ *]{}\n?\z",
            regex::escape(name)
        ))?;
        let cap = re
            .captures(&line)
            .with_context(|| format!("Checksum mismatch: {name}"))?;
        let d = digest(&image)?;
        if d != cap[1] {
            bail!("Checksum mismatch: {name}")
        };
        result.insert(
            name.to_owned(),
            json!({"size":image.metadata()?.len(),"sha256":d}),
        );
    }
    Ok(Value::Object(result))
}
fn main() -> Result<()> {
    let mut a = env::args().skip(1);
    let mut images = None;
    while let Some(v) = a.next() {
        match v.as_str() {
            "--images" => images = Some(a.next().context("--images requires a directory")?),
            "--help" | "-h" => {
                println!("Usage: candidate_47 [--images DIRECTORY]");
                return Ok(());
            }
            _ => bail!("Unexpected argument {v}"),
        }
    }
    let home = tempfile::tempdir()?;
    keyring(&home.path().join("iso.gpg"))?;
    let mut report = plan()?;
    report["verified_image_checksums"] = match images {
        Some(p) => check_images(Path::new(&p))?,
        None => Value::Null,
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory() {
        let d = tempfile::tempdir().unwrap();
        let names = images().unwrap();
        for name in &names {
            let path = d.path().join(name);
            fs::write(&path, name.as_bytes()).unwrap();
            fs::write(
                d.path().join(format!("{name}.sha256")),
                format!("{}  {name}\n", digest(&path).unwrap()),
            )
            .unwrap()
        }
        assert_eq!(
            check_images(d.path()).unwrap().as_object().unwrap().len(),
            2
        );
        let candidate = plan().unwrap();
        assert_eq!(candidate["publish"], false);
        assert_eq!(candidate["prerelease"], true);
        assert_eq!(candidate["title"], "FurrOS 1.0-beta5 · ОТКРЫТЫЙ БЕТА-ТЕСТ");
        assert_eq!(candidate["migration"], Value::Null);
        assert_eq!(
            candidate["repository"],
            json!(["arch-lite-beta5.tar", "arch-offline-beta5.tar"])
        );
        fs::write(d.path().join(&names[0]), b"corrupted").unwrap();
        assert!(check_images(d.path()).is_err())
    }
}
