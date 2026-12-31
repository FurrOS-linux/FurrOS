//! Compare package sets and hash/signature bytes in both repository indexes.
use crate::{command_text, digest, regular};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};
pub type Fields = BTreeMap<String, String>;
pub(crate) type Index = (BTreeMap<String, Fields>, BTreeSet<String>);
fn parse_index(label: &str, output: &str) -> Result<Index> {
    let mut packages = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut current = None;
    for section in output.trim().split("\n\n") {
        let (field, value) = section.split_once('\n').unwrap_or((section, ""));
        if field == "%FILENAME%" {
            if packages.insert(value.to_owned(), Fields::new()).is_some() {
                bail!("{label}: repeated package file {value}")
            };
            current = Some(value.to_owned())
        };
        if ["%NAME%", "%SHA256SUM%", "%PGPSIG%"].contains(&field) {
            let fields = packages
                .get_mut(
                    current
                        .as_ref()
                        .context("package metadata is missing its filename")?,
                )
                .context("package metadata is missing its filename")?;
            if fields.insert(field.to_owned(), value.to_owned()).is_some() {
                bail!("{label}: repeated package field {field}")
            }
        };
        if field == "%NAME%" && !names.insert(value.to_owned()) {
            bail!("{label}: repeated package name {value}")
        }
    }
    Ok((packages, names))
}
fn check(index: &Index, expected: &BTreeMap<String, (String, Vec<u8>)>) -> Result<()> {
    let (packages, names) = index;
    let required = [
        "furros-academy",
        "furros-branding",
        "furros-drivers",
        "furros-keyring",
        "furros-mirrorlist",
        "furros-staya",
        "furros-wallpapers",
    ];
    let split = [
        "furros-core",
        "furros-update",
        "furros-control-center",
        "furros-report",
        "furros-desktop",
    ];
    if split.iter().any(|n| names.contains(*n)) && !split.iter().all(|n| names.contains(*n)) {
        bail!("incomplete FurrOS 4.7 package set")
    };
    if !required.iter().all(|n| names.contains(*n)) || packages.keys().ne(expected.keys()) {
        bail!("the index package set does not match the signed release packages")
    };
    for (n, (sha, sig)) in expected {
        let f = &packages[n];
        if f.get("%NAME%").is_none_or(|x| x.is_empty())
            || f.get("%SHA256SUM%") != Some(sha)
            || STANDARD.decode(f.get("%PGPSIG%").map(String::as_str).unwrap_or(""))? != *sig
        {
            bail!("the index hash or embedded signature does not match {n}")
        }
    }
    Ok(())
}

pub(crate) fn describe(root: &Path, n: &str) -> Result<Index> {
    regular(&root.join(n))?;
    let out = command_text(Command::new("bsdtar").current_dir(root).args([
        "-xOf",
        n,
        "--include",
        "*/desc",
    ]))?;
    parse_index(n, &out)
}

pub fn verify(
    root: &Path,
    names: impl IntoIterator<Item = String>,
) -> Result<BTreeMap<String, Fields>> {
    let mut expected = BTreeMap::new();
    let pattern = regex::Regex::new(r"^[A-Za-z0-9][A-Za-z0-9.+_:-]*\.pkg\.tar\.zst$")?;
    for name in names {
        if !pattern.is_match(&name) || expected.contains_key(&name) {
            bail!("Invalid or repeated package name: {name}");
        }
        let pkg = root.join(&name);
        let sig = root.join(format!("{name}.sig"));
        regular(&pkg)?;
        regular(&sig)?;
        let signature = fs::read(sig)?;
        if signature.is_empty() {
            bail!("Missing detached signature for {name}");
        }
        expected.insert(name, (digest(&pkg)?, signature));
    }
    let inspect = |n: &str| -> Result<Index> {
        let index = describe(root, n)?;
        check(&index, &expected)?;
        Ok(index)
    };
    let db = inspect("furros.db")?;
    if db != inspect("furros.files")? {
        bail!("package metadata in the two indexes differs")
    }
    Ok(db.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_and_missing() {
        assert!(parse_index("db", "%NAME%\na").is_err());
        assert!(parse_index("db", "%FILENAME%\nx\n\n%NAME%\na\n\n%NAME%\nb").is_err());
        assert!(parse_index(
            "db",
            "%FILENAME%\nx\n\n%NAME%\na\n\n%FILENAME%\ny\n\n%NAME%\na"
        )
        .is_err());
        assert!(parse_index("db", "%FILENAME%\nx\n\n%NAME%\na").is_ok())
    }
}
