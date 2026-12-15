use super::{json, manifest::archive, strings, Result, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

fn matches(path: &Path, expected: &str, buf: &mut [u8]) -> std::io::Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    loop {
        let n = file.read(buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(format!("{:x}", digest.finalize()) == expected)
}

// Read only. The caller owns the cache and applies changes only after the
// complete manifest has been checked. Keep memory bounded for large packages.
pub fn check(p: &Value) -> Result<Value> {
    let cache = Path::new(p["directory"].as_str().ok_or("missing cache path")?);
    let source = p.get("offline").and_then(Value::as_str).map(Path::new);
    let files = p["files"].as_object().ok_or("invalid manifest")?;
    if files.is_empty() {
        return Err("empty package manifest");
    }
    let mut invalid = Vec::new();
    let mut reuse = Vec::new();
    let mut buf = vec![0; 256 * 1024];
    for (name, hash) in files {
        let digest = hash.as_str().ok_or("invalid checksum")?;
        if !archive(name)
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("invalid cached package");
        }
        let target = cache.join(name);
        let valid = matches(&target, digest, &mut buf).unwrap_or(false);
        if !valid {
            invalid.push(name);
        }
        if let Some(dir) = source {
            let original = dir.join(name);
            if (valid && target.read_link().ok().as_ref() == Some(&original))
                || (!valid && matches(&original, digest, &mut buf).unwrap_or(false))
            {
                reuse.push(name);
            }
        }
    }
    Ok(json!({"invalid":invalid,"reuse":reuse}))
}

pub fn missing(p: &Value) -> Result<Value> {
    let installed: BTreeSet<_> = strings(&p["installed"])?.into_iter().collect();
    let mut missing = BTreeSet::new();
    for target in strings(&p["targets"])? {
        if installed.contains(target) {
            continue;
        }
        if let Some(group) = p["groups"].get(target) {
            for pkg in strings(group)? {
                if !installed.contains(pkg) {
                    missing.insert(pkg);
                }
            }
        } else {
            missing.insert(target);
        }
    }
    Ok(json!(missing))
}

pub fn mirrors(p: &Value) -> Result<Value> {
    let mut result = BTreeMap::new();
    for line in p.as_str().ok_or("invalid mirror manifest")?.lines() {
        let Some(row) = line.strip_prefix("FURROS-MIRROR ") else {
            continue;
        };
        let fields: Vec<_> = row.split_whitespace().collect();
        let [repo, name, size] = fields[..] else {
            return Err("invalid mirror row");
        };
        if !archive(name)
            || !repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || !size.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("invalid mirror entry");
        }
        let bytes = size.parse::<u64>().map_err(|_| "invalid package size")?;
        if result
            .insert(name, (repo, bytes))
            .is_some_and(|old| old != (repo, bytes))
        {
            return Err("conflicting package mirrors");
        }
    }
    if result.is_empty() {
        return Err("empty mirror transaction");
    }
    Ok(json!(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_cache() {
        let name = "sample-1-any.pkg.tar.zst";
        let dir = std::env::temp_dir().join(format!("furros-cache-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(name);
        let mut p = json!({"directory":dir,"files":{}});
        p["files"][name] =
            json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(check(&p).unwrap()["invalid"], json!([name]));
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(check(&p).unwrap()["invalid"], json!([]));
        std::fs::write(&file, b"abd").unwrap();
        assert_eq!(check(&p).unwrap()["invalid"], json!([name]));
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn groups_and_mirrors() {
        let p = json!({"installed":["a"],"targets":["group","c","b"],"groups":{"group":["a","b"]}});
        assert_eq!(missing(&p).unwrap(), json!(["b", "c"]));
        assert_eq!(
            mirrors(&json!("FURROS-MIRROR core linux.pkg.tar.zst 1024")).unwrap()
                ["linux.pkg.tar.zst"],
            json!(["core", 1024])
        );
        assert!(mirrors(&json!("FURROS-MIRROR core ../linux.pkg.tar.zst 1024")).is_err());
        assert!(mirrors(&json!("noise")).is_err());
    }
}
