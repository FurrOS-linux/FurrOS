//! Parse the machine-readable lines emitted by pacman -Sp.
use super::{json, Result, Value};
use std::collections::BTreeMap;

pub(super) fn archive(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once(".pkg.tar") else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+@:-".contains(&c))
        && (extension.is_empty()
            || extension.strip_prefix('.').is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            }))
}

pub fn checksums(data: &Value) -> Result<Value> {
    let mut packages = BTreeMap::new();
    for line in data.as_str().ok_or("invalid manifest")?.lines() {
        let Some(entry) = line.strip_prefix("FURROS-PACKAGE ") else {
            continue;
        };
        let (file, digest) = entry
            .split_once(' ')
            .ok_or("invalid package manifest entry")?;
        if !archive(file)
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("invalid package manifest entry");
        }
        if packages
            .insert(file, digest)
            .is_some_and(|old| old != digest)
        {
            return Err("conflicting package checksums");
        }
    }
    if packages.is_empty() {
        return Err("empty base package transaction");
    }
    Ok(json!(packages))
}

pub fn download_size(data: &Value) -> Result<Value> {
    let mut total = None;
    for line in data
        .as_str()
        .ok_or("invalid package download size")?
        .lines()
    {
        if let Some(size) = line.strip_prefix("FURROS-DOWNLOAD-SIZE ") {
            if !size.bytes().all(|b| b.is_ascii_digit()) {
                return Err("invalid package download size");
            }
            let bytes = size
                .parse::<u64>()
                .map_err(|_| "invalid package download size")?;
            total = Some(
                bytes
                    .checked_add(total.unwrap_or(0))
                    .ok_or("package download size overflow")?,
            );
        }
    }
    total
        .map(Value::from)
        .ok_or("missing package download size")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_rules() {
        let digest = "a".repeat(64);
        let file = "linux-1-x86_64.pkg.tar.zst";
        let row = format!("FURROS-PACKAGE {file} {digest}");
        let result = checksums(&json!(format!("noise\n{row}\n{row}\n"))).unwrap();
        assert_eq!(result[file], digest);
        assert!(checksums(&json!(format!(
            "{row}\nFURROS-PACKAGE {file} {}",
            "b".repeat(64)
        )))
        .is_err());
        assert!(checksums(&json!("no packages")).is_err());
        assert!(checksums(&json!(format!("FURROS-PACKAGE folder/{file} {digest}"))).is_err());
        assert!(checksums(&json!(format!("FURROS-PACKAGE {file} 123"))).is_err());
    }
    #[test]
    fn byte_limits() {
        assert_eq!(
            download_size(&json!(
                "notice\nFURROS-DOWNLOAD-SIZE 0\nFURROS-DOWNLOAD-SIZE 50"
            ))
            .unwrap(),
            50
        );
        for case in [
            "",
            "FURROS-DOWNLOAD-SIZE -1",
            "FURROS-DOWNLOAD-SIZE 18446744073709551615\nFURROS-DOWNLOAD-SIZE 1",
        ] {
            assert!(download_size(&json!(case)).is_err());
        }
    }
}
