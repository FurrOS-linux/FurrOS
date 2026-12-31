use anyhow::{bail, Context, Result};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

pub fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn digest(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path).with_context(|| format!("Read {path:?}"))?;
    let mut h = Sha256::new();
    let mut b = [0; 1024 * 64];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
pub fn regular(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.file_type().is_file() {
        bail!("Expected regular file {}", path.display())
    }
    Ok(())
}
pub fn copy_new(source: &Path, target: &Path) -> Result<()> {
    regular(source)?;
    let mut src = fs::File::open(source)?;
    let mut dst = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    std::io::copy(&mut src, &mut dst)?;
    dst.flush()?;
    Ok(())
}
pub fn command_text(command: &mut Command) -> Result<String> {
    let o = command.output()?;
    if !o.status.success() {
        bail!("Command failed: {}", String::from_utf8_lossy(&o.stderr))
    };
    Ok(String::from_utf8(o.stdout)?)
}
pub mod apt;
pub mod arch;
pub mod archives;
pub mod cachyos;
pub mod extract;
pub mod feeds;
pub mod fetch;
pub mod inputs;
pub mod iso;
pub mod legacy_feeds;
pub mod media;
pub mod mirror_check;
pub mod payload;
pub mod repo_index;
pub mod repository;
#[path = "../../../src/signed_status.rs"]
mod signed_status;
pub mod staged;
mod strict_json;
pub mod ubuntu_sources;

pub mod repo_urls {
    use super::*;
    pub fn repository_urls(values: &[String]) -> Result<Vec<String>> {
        let allowed = Regex::new(r"^https://([A-Za-z0-9.-]+)(?::[0-9]+)?(?:/[A-Za-z0-9._/-]*)?$")?;
        let mut urls = vec![];
        for candidate in values {
            let cap = allowed
                .captures(candidate)
                .context("Expected a plain HTTPS repository URL.")?;
            let hostname = cap[1].trim_end_matches('.').to_ascii_lowercase();
            if hostname.is_empty() || hostname == "invalid" || hostname.ends_with(".invalid") {
                bail!("The repository URL still points to a placeholder.")
            };
            let url = candidate.trim_end_matches('/').to_owned();
            if !urls.contains(&url) {
                urls.push(url)
            }
        }
        if urls.is_empty() {
            bail!("No HTTPS repository URLs configured.")
        };
        Ok(urls)
    }
    pub fn mirrorlist_text(values: &[String]) -> Result<String> {
        Ok(repository_urls(values)?
            .iter()
            .map(|u| format!("Server = {u}\n"))
            .collect())
    }
    pub fn read_mirrorlist(path: &Path, version: Option<&str>) -> Result<Vec<String>> {
        parse_mirrorlist(&fs::read_to_string(path)?, version)
    }
    pub(crate) fn parse_mirrorlist(content: &str, version: Option<&str>) -> Result<Vec<String>> {
        let directive = Regex::new(r"^Server\s*=\s*(\S+)$")?;
        let entries = content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                directive
                    .captures(l)
                    .map(|c| c[1].to_owned())
                    .context("Unexpected directive in the mirrorlist.")
            })
            .collect::<Result<Vec<_>>>()?;
        let urls = repository_urls(&entries)?;
        let Some(version) = version else {
            return Ok(urls);
        };
        if !Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]{0,62}$")?.is_match(version) {
            bail!("Invalid FurrOS repository version.")
        };
        let mut result = vec![];
        for mut u in urls {
            if [
                "https://furros.xyz/repo/x86_64",
                "https://furros.online/repo/x86_64",
                "https://furros.ru/repo/x86_64",
            ]
            .contains(&u.as_str())
            {
                u = format!("{}/{version}/x86_64", u.strip_suffix("/x86_64").unwrap())
            };
            if !result.contains(&u) {
                result.push(u)
            }
        }
        Ok(result)
    }
}
pub mod profile_config {
    use super::*;
    pub fn terminal_settings(stock: &str) -> String {
        stock.replacen("if [[ -z ${FURROS_NO_FETCH-}","if ! command grep -Fqx FASTFETCH=0 /etc/furros/settings.conf 2>/dev/null &&\n        [[ -z ${FURROS_NO_FETCH-}",1)
    }
    pub fn awesome_config(stock: &str) -> String {
        let s = Regex::new(r"(?m)^([ \t]*)beautiful\.init\([^\n]*\)[ \t]*$")
            .unwrap()
            .replace_all(
                stock,
                r#"${1}beautiful.init(os.getenv("HOME") .. "/.config/awesome/furros-theme.lua")"#,
            );
        let s = Regex::new(r#"(?m)^([ \t]*)terminal = "xterm"[ \t]*$"#)
            .unwrap()
            .replace_all(&s, r#"${1}terminal = "alacritty""#);
        format!(
            "{}\n\n{}",
            s.trim_end(),
            r#"awful.spawn.once("furros-firstrun")
awful.spawn.once("furros-picom")
awful.spawn.once("nm-applet")
awful.spawn.once("/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1")
awful.spawn.once("furros-wallpaper")
pcall(dofile, os.getenv("HOME") .. "/.config/awesome/furros-keys.lua")
"#
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(
            repo_urls::repository_urls(&[
                "https://furros.xyz/repo/".into(),
                "https://furros.xyz/repo".into()
            ])
            .unwrap(),
            vec!["https://furros.xyz/repo"]
        );
        for u in [
            "http://furros.xyz",
            "https://test.invalid",
            "https://furros.xyz/?q=x",
            "https://u@host",
        ] {
            assert!(repo_urls::repository_urls(&[u.into()]).is_err());
        }
    }
    #[test]
    fn mirror() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("mirrorlist");
        fs::write(
            &p,
            "# test\nServer = https://furros.xyz/repo/x86_64\nServer = https://host.org/\n",
        )
        .unwrap();
        assert_eq!(
            repo_urls::read_mirrorlist(&p, Some("1.0-beta.4.7")).unwrap(),
            vec![
                "https://furros.xyz/repo/1.0-beta.4.7/x86_64",
                "https://host.org"
            ]
        );
    }
    #[test]
    fn sha() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a");
        fs::write(&p, "abc").unwrap();
        assert_eq!(
            digest(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
