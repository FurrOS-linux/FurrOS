//! Independently compute crate source identifiers from the release checkout.
//! Never execute the binaries under inspection.
use super::files::NATIVE_GROUPS;
use anyhow::{ensure, Context, Result};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn collect(root: &Path, rel: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    let path = root.join(rel);
    let meta =
        fs::symlink_metadata(&path).with_context(|| format!("Missing input {}", path.display()))?;
    if meta.is_dir() {
        for child in fs::read_dir(&path)? {
            collect(root, &rel.join(child?.file_name()), files)?;
        }
    } else {
        ensure!(
            meta.is_file(),
            "Expected a source file at {}",
            path.display()
        );
        files.push(rel.to_owned());
    }
    Ok(())
}
pub(super) fn stamp(checkout: &Path, group: &str) -> Result<String> {
    let src = checkout.join("src").canonicalize()?;
    let root = src.join(group);
    let additional = fs::read_to_string(root.join("native-inputs"))?;
    let mut files = Vec::new();
    for rel in [
        "build.rs",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "native-inputs",
    ]
    .into_iter()
    .chain(additional.lines())
    {
        ensure!(
            !rel.is_empty()
                && Path::new(rel).is_relative()
                && root.join(rel).canonicalize()?.starts_with(&src),
            "Missing {group} input {rel}"
        );
        collect(&root, Path::new(rel), &mut files)?;
    }
    let mut names = files
        .into_iter()
        .map(|f| {
            Ok(f.to_str()
                .context("Expected UTF-8 path")?
                .replace('\\', "/"))
        })
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    let mut digest = Sha256::new();
    for name in names {
        let text = fs::read_to_string(root.join(&name))?;
        digest.update(name);
        digest.update([0]);
        digest.update(text.replace("\r\n", "\n"));
        digest.update([0]);
    }
    let cargo = fs::read_to_string(root.join("Cargo.toml"))?;
    let version = Regex::new(r#"(?m)^version\s*=\s*"([^"]+)""#)?
        .captures(&cargo)
        .context("No version in Cargo.toml")?;
    Ok(format!("{} source {:x}", &version[1], digest.finalize()))
}

pub(super) fn x86_64(data: &[u8]) -> bool {
    data.starts_with(b"\x7fELF\x02\x01") && data.get(18..20) == Some(b"\x3e\x00")
}
fn identity<'a>(name: &str, data: &'a [u8]) -> Result<&'a str> {
    ensure!(x86_64(data), "Expected an x86_64 executable for {name}");
    let exe = name.rsplit('/').next().context("Missing executable name")?;
    let pattern = format!(
        r"{} ([a-zA-Z0-9._+-]+ source [a-f0-9]{{64}})",
        regex::escape(exe)
    );
    let matcher = regex::bytes::Regex::new(&pattern)?;
    let id = matcher
        .captures(data)
        .and_then(|m| m.get(1))
        .with_context(|| format!("Missing build ID in {name}"))?;
    Ok(std::str::from_utf8(id.as_bytes())?)
}

#[derive(Default)]
pub(super) struct Builds(BTreeMap<&'static str, String>);
impl Builds {
    pub fn observe(&mut self, name: &str, data: &[u8], checkout: Option<&Path>) -> Result<()> {
        let Some((group, _)) = NATIVE_GROUPS
            .into_iter()
            .find(|(_, files)| files.contains(&name))
        else {
            return Ok(());
        };
        let id = identity(name, data)?;
        use std::collections::btree_map::Entry;
        match self.0.entry(group) {
            Entry::Occupied(value) => ensure!(
                value.get() == id,
                "Inconsistent {group} builds in the Live image"
            ),
            Entry::Vacant(slot) => {
                if let Some(path) = checkout {
                    ensure!(
                        id == stamp(path, group)?,
                        "Unexpected {group} build for {name}"
                    );
                }
                slot.insert(id.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn elf(s: &str) -> Vec<u8> {
        let mut data = b"\x7fELF\x02\x01".to_vec();
        data.resize(18, 255);
        data.extend_from_slice(b"\x3e\x00");
        data.extend_from_slice(s.as_bytes());
        data
    }
    #[test]
    fn compares_identity_without_launching_tools() {
        let mut group = Builds::default();
        for (i, p) in NATIVE_GROUPS[0].1.iter().take(2).enumerate() {
            let name = p.rsplit('/').next().unwrap();
            let data = elf(&format!("{name} 4.7 source {}", "a".repeat(64)));
            assert!(identity("different", &data).is_err());
            if i == 1 {
                let other = elf(&format!("{name} 4.7 source {}", "b".repeat(64)));
                assert!(group.observe(p, &other, None).is_err());
            }
            group.observe(p, &data, None).unwrap();
            assert!(identity(name, &data[..data.len() - 1]).is_err());
        }
    }
    #[test]
    fn newline_normalization_and_extra_inputs() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("src/crate");
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(base.join("native-inputs"), "../shared\n").unwrap();
        fs::write(base.join("Cargo.toml"), "version = \"1\"\n").unwrap();
        for file in ["build.rs", "Cargo.lock", "src/lib.rs", "../shared"] {
            fs::write(base.join(file), "test\r\n").unwrap();
        }
        let first = stamp(tmp.path(), "crate").unwrap();
        fs::write(base.join("../shared"), "test\n").unwrap();
        assert_eq!(first, stamp(tmp.path(), "crate").unwrap());
        fs::write(base.join("../shared"), "changed\n").unwrap();
        assert_ne!(first, stamp(tmp.path(), "crate").unwrap());
        fs::write(base.join("native-inputs"), "../../\n").unwrap();
        assert!(stamp(tmp.path(), "crate").is_err());
    }
}
