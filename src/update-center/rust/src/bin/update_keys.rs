use furros_update_tools::{checked, err, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const KEYS: &str = "/usr/share/pacman/keyrings";
const RETIRED: &str = "/usr/share/furros/revoked-signers";
const CONFIG: [&str; 3] = [
    "/etc/pacman.conf",
    "/etc/pacman.d/furros-mirrorlist",
    "/etc/pacman.d/mirrorlist",
];
fn fingerprint(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'A'..=b'F'))
}
fn check_policy(
    trusted: &str,
    revoked: &str,
    expected: &str,
) -> Result<(String, BTreeSet<String>)> {
    let t = trusted.trim().to_ascii_uppercase();
    let (signer, owner) = t
        .split_once(':')
        .ok_or_else(|| err("Invalid FurrOS trust record."))?;
    if !fingerprint(signer) || owner != "4:" {
        return Err(err("Invalid FurrOS trust record."));
    }
    let set = |s: &str| {
        s.to_ascii_uppercase()
            .lines()
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    };
    let retired = set(revoked);
    if retired.is_empty() || retired.iter().any(|f| !fingerprint(f)) {
        return Err(err("Invalid FurrOS retirement list."));
    }
    if retired != set(expected) || retired.contains(signer) {
        return Err(err(
            "FurrOS keyring and installed retirement policy disagree.",
        ));
    }
    Ok((signer.to_owned(), retired))
}
type KeyMap = BTreeMap<String, (String, String)>;
fn public_keys(records: &str) -> Result<KeyMap> {
    let mut keys = KeyMap::new();
    let mut primary = None;
    for line in records.lines() {
        let f: Vec<_> = line.split(':').collect();
        match f[0] {
            "pub" => {
                if f.len() < 12 {
                    return Err(err("Incomplete public key record."));
                }
                primary = Some((f[1].to_owned(), f[11].to_owned()));
            }
            "sub" => primary = None,
            "fpr" => {
                if let Some(p) = primary.take() {
                    if f.len() < 10 || f[9].is_empty() {
                        return Err(err("Missing primary fingerprint."));
                    }
                    keys.insert(f[9].to_ascii_uppercase(), p);
                }
            }
            _ => (),
        }
    }
    Ok(keys)
}
fn version(m: &fs::Metadata) -> (u64, u64, i64, i64, i64, i64, u64) {
    (
        m.dev(),
        m.ino(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
        m.len(),
    )
}
fn owner_safe(m: &fs::Metadata) -> bool {
    m.uid() == 0 && m.mode() & 0o022 == 0
}
fn snapshot(home: &Path) -> Result<KeyMap> {
    let dir = fs::symlink_metadata(home)?;
    if !dir.is_dir() || !owner_safe(&dir) {
        return Err(err(format!(
            "Check the owner and permissions of {}.",
            home.display()
        )));
    }
    let rings: Vec<_> = ["pubring.gpg", "pubring.kbx"]
        .iter()
        .map(|n| home.join(n))
        .filter(|p| p.exists())
        .collect();
    if rings.len() != 1 {
        return Err(err("Cannot identify a single pacman public keyring."));
    }
    let files = [home.join("trustdb.gpg"), rings[0].clone()];
    let work = tempfile::Builder::new()
        .prefix("furros-key-check-")
        .tempdir()?;
    let mut before = vec![];
    for p in &files {
        let m = fs::symlink_metadata(p)?;
        if !m.is_file() || m.len() == 0 {
            return Err(err(format!(
                "Expected a non-empty regular file at {}.",
                p.display()
            )));
        }
        if !owner_safe(&m) {
            return Err(err(format!(
                "Check the owner and permissions of {}.",
                p.display()
            )));
        }
        before.push(version(&m));
        fs::copy(p, work.path().join(p.file_name().unwrap()))?;
    }
    if version(&fs::symlink_metadata(home)?) != version(&dir) {
        return Err(err(
            "Keyring changed during the check. Retry after the update.",
        ));
    }
    for (p, v) in files.iter().zip(before) {
        if version(&fs::symlink_metadata(p)?) != v {
            return Err(err(
                "Keyring changed during the check. Retry after the update.",
            ));
        }
    }
    let o = Command::new("/usr/bin/timeout")
        .args([
            "-k",
            "3",
            "30",
            "/usr/bin/gpg",
            "--no-options",
            "--batch",
            "--homedir",
        ])
        .arg(work.path())
        .args([
            "--no-autostart",
            "--no-auto-check-trustdb",
            "--with-colons",
            "--list-keys",
        ])
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin")
        .stdin(Stdio::null())
        .output()?;
    if !o.status.success() {
        return Err(err("Could not read public keyring."));
    }
    public_keys(&String::from_utf8_lossy(&o.stdout))
}
fn verify(keys: &KeyMap, signer: &str, retired: &BTreeSet<String>) -> Result<Vec<String>> {
    let valid = keys.get(signer).is_some_and(|(v, f)| {
        matches!(v.as_str(), "f" | "u") && !f.contains('D') && f.contains('S')
    });
    if !valid {
        return Err(err(format!(
            "Package signer {signer} is missing, untrusted or unusable."
        )));
    }
    let mut messages = vec![format!(
        "FurrOS package signer {signer} is trusted and usable."
    )];
    for key in retired {
        match keys.get(key) {
            None => messages.push(format!("Retired signer {key} is absent. This is expected.")),
            Some((v, f)) if v == "r" || f.contains('D') => {
                messages.push(format!("Retired signer {key} is revoked or disabled."))
            }
            _ => return Err(err(format!("Retired signer {key} is still enabled."))),
        }
    }
    Ok(messages)
}
fn execute() -> Result<()> {
    for config in CONFIG {
        let p = PathBuf::from(format!("{config}.pacnew"));
        match fs::symlink_metadata(&p) {
            Ok(_) => println!("Review pending configuration: {}", p.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let path = Path::new(KEYS);
    let (signer, retired) = check_policy(
        &fs::read_to_string(path.join("furros-trusted"))?,
        &fs::read_to_string(path.join("furros-revoked"))?,
        &fs::read_to_string(RETIRED)?,
    )?;
    let home = PathBuf::from(checked(&["/usr/bin/pacman-conf", "GPGDir"], 10)?);
    if !home.is_absolute() {
        return Err(err("Invalid pacman GPGDir."));
    }
    for message in verify(&snapshot(&home)?, &signer, &retired)? {
        println!("{message}")
    }
    Ok(())
}
fn main() {
    furros_update_tools::show_version!();
    if let Err(e) = execute() {
        eprintln!("FurrOS keyring check failed: {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy() {
        let a = "A".repeat(40);
        let b = "B".repeat(40);
        assert!(check_policy(&format!("{a}:4:"), &b, &b).is_ok());
        assert!(check_policy(&format!("{a}:4:"), &a, &a).is_err());
        assert!(check_policy(&format!("{a}:3:"), &b, &b).is_err());
    }
    #[test]
    fn checks_reject_untrusted() {
        let key = "A".repeat(40);
        let mut m = KeyMap::new();
        m.insert(key.clone(), ("f".into(), "SC".into()));
        assert!(verify(&m, &key, &BTreeSet::new()).is_ok());
        m.get_mut(&key).unwrap().1.push('D');
        assert!(verify(&m, &key, &BTreeSet::new()).is_err());
    }
}
