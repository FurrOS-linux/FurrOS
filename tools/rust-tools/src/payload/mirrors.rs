//! Keep the pre-release, generic and stable package channels distinct.
use super::files::{REPO_METADATA, UPDATE_INDEX};
use crate::{arch, digest, fetch, inputs, mirror_check, repo_urls};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn host_path(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (authority, path) = rest.split_once('/')?;
    let host = authority.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() || authority.contains('@') {
        return None;
    }
    Some((host, path.split(['?', '#']).next()?))
}

/// Include lines only contribute to the section that actually references them.
pub(super) fn count(conf: &str, list: &str) -> Result<BTreeMap<String, usize>> {
    let mut sections: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut current = None;
    let host = |line: &str| {
        let (key, value) = line.split('#').next()?.split_once('=')?;
        let (server, path) = host_path(value.trim())?;
        (key.trim() == "Server" && path.contains("$repo")).then_some(server)
    };
    for line in conf.lines() {
        let text = line.split('#').next().unwrap_or("").trim();
        if let Some(section) = text.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = Some(sections.entry(section).or_default());
        } else if let Some(rows) = current.as_mut() {
            if text.split_once('=').is_some_and(|(key, value)| {
                key.trim() == "Include" && value.trim() == "/etc/pacman.d/mirrorlist"
            }) {
                rows.extend(list.lines().filter_map(host));
            } else if let Some(server) = host(text) {
                rows.insert(server);
            }
        }
    }
    let mut counts = BTreeMap::new();
    for repo in ["core", "extra", "multilib"] {
        if repo == "multilib" && !sections.contains_key(repo) {
            continue;
        }
        let n = sections.get(repo).map_or(0, BTreeSet::len);
        ensure!(n >= 3, "Too few distinct HTTPS mirrors for [{repo}]: {n}");
        counts.insert(repo.into(), n);
    }
    Ok(counts)
}

pub(super) fn servers(
    text: &str,
    version: &str,
    against_checkout: bool,
    published: bool,
) -> Result<Vec<String>> {
    let versioned_only = matches!(version, arch::BETA | "1.0-beta.4.7-rc2");
    if text
        .lines()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        ensure!(
            !published || !versioned_only,
            "Prerelease packages require three versioned project mirrors"
        );
        ensure!(
            !published,
            "The embedded mirrorlist has no published HTTPS repositories"
        );
        return Ok(vec![]);
    }
    let urls = repo_urls::parse_mirrorlist(text, (!versioned_only).then_some(version))?;
    if versioned_only {
        let expected = fetch::HOSTS.map(|host| format!("https://{host}/repo/{version}/x86_64"));
        ensure!(
            urls.len() == expected.len() && expected.iter().all(|u| urls.contains(u)),
            "Prerelease packages require three versioned project mirrors"
        );
    }
    let mut hosts = BTreeSet::new();
    let expected = format!("repo/{version}/x86_64");
    for url in &urls {
        // Non-project repositories can be at the root of their host.
        let normalized = format!("{}/", url.trim_end_matches('/'));
        let (host, path) = host_path(&normalized).context("Invalid HTTPS mirror URL")?;
        ensure!(
            !fetch::HOSTS.contains(&host.as_str()) || path.trim_end_matches('/') == expected,
            "Project package URL {url} does not match repository version {version}"
        );
        hosts.insert(host);
    }
    ensure!(
        !against_checkout || hosts.len() >= 3,
        "Expected three independent FurrOS mirror hosts"
    );
    Ok(urls)
}

type Pins = BTreeMap<&'static str, String>;
fn pins(value: &Value) -> Result<Pins> {
    UPDATE_INDEX
        .into_iter()
        .map(|name| {
            Ok((
                name,
                arch::sha(&value["offline"]["files"][name])?.to_owned(),
            ))
        })
        .collect()
}

fn published_pins(repo: &Path, checkout: &Path, version: &str) -> Result<Pins> {
    if !matches!(version, arch::STABLE | arch::BETA) {
        return UPDATE_INDEX
            .into_iter()
            .map(|name| Ok((name, digest(&repo.join(name))?)))
            .collect();
    }
    let config =
        inputs::read_manifest(&checkout.join(format!("tools/arch-inputs-{version}.json")))?;
    if version == arch::STABLE && arch::version()? == arch::BETA {
        ensure!(
            config == inputs::archived_inputs()?,
            "Wrong archive for the stable 4.7 release"
        );
    } else {
        arch::validate(&config)?;
    }
    let embedded = REPO_METADATA
        .into_iter()
        .map(|name| Ok((name, digest(&repo.join(name))?)))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        arch::EDITIONS.iter().any(|edition| embedded
            .iter()
            .all(|(name, sha)| config[*edition]["files"][*name] == *sha)),
        "Embedded repository metadata differs from both signed release inputs"
    );
    // Installed systems use the full database even when the Live image is Lite.
    pins(&config)
}

const MAX: u64 = 16 * 1024 * 1024;

fn read_index(url: &str, expected: &str) -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    for attempt in 0..3 {
        let result = fetch::curl(file.path(), MAX, 15)
            .args([
                "--user-agent",
                "FurrOS/4.7 mirror check",
                "--header",
                "Accept-Encoding: identity",
                "--write-out",
                "%{http_code}",
                "--url",
                url,
            ])
            .output()?;
        if result.status.success() {
            let size = fs::metadata(file.path())?.len();
            ensure!(
                result.stdout == b"200"
                    && (1..=MAX).contains(&size)
                    && digest(file.path())? == expected,
                "Published {url} differs from the signed index for this release"
            );
            return Ok(());
        }
        // Only retry transport failures. An HTTP error or wrong digest is conclusive.
        if attempt == 2 || !matches!(result.status.code(), Some(7 | 28 | 52 | 55 | 56)) {
            bail!(
                "Published repository unavailable at {url}: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            )
        }
    }
    bail!("Published repository unavailable at {url}")
}
fn verify_indexes(mirrors: &[String], pins: &Pins) -> Result<()> {
    ensure!(!mirrors.is_empty(), "No published HTTPS repositories");
    for server in mirrors {
        for (index, sha) in pins {
            read_index(&format!("{server}/{index}"), sha)?;
        }
    }
    Ok(())
}
pub(super) fn published(
    repo: &Path,
    checkout: &Path,
    version: &str,
    servers: &[String],
) -> Result<Option<Vec<String>>> {
    let target = published_pins(repo, checkout, version)?;
    mirror_check::require_curl("https")?;
    verify_indexes(servers, &target)?;
    if version != arch::BETA {
        return Ok(None);
    }
    let mut stable = vec![];
    let mut hosts = fetch::HOSTS;
    hosts.sort();
    for host in hosts {
        stable.push(format!("https://{host}/repo/x86_64"));
        stable.push(format!("https://{host}/repo/{}/x86_64", arch::STABLE));
    }
    verify_indexes(&stable, &pins(&inputs::archived_inputs()?)?)?;
    Ok(Some(stable))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires signed-repositories.sh"]
    fn both_editions_use_the_offline_index() {
        let base = std::env::var_os("FURROS_TEST_REPOS").unwrap();
        let base = Path::new(&base);
        let work = tempfile::tempdir().unwrap();
        let tree = work.path();
        let name = format!("arch-inputs-{}.json", arch::BETA);
        fs::create_dir(tree.join("tools")).unwrap();
        let manifest = tree.join("tools").join(&name);
        fs::copy(base.join("native").join(&name), &manifest).unwrap();
        let reference = inputs::read_manifest(&manifest).unwrap();
        let pins = pins(&reference).unwrap();
        assert_ne!(
            reference["lite"]["files"]["furros.db"],
            reference["offline"]["files"]["furros.db"]
        );
        for edition in arch::EDITIONS {
            let repo = base.join(edition);
            assert_eq!(published_pins(&repo, tree, arch::BETA).unwrap(), pins);
        }
        let mixed = tree.join("mixed");
        fs::create_dir(&mixed).unwrap();
        for name in REPO_METADATA {
            let edition = if name == "furros.db" {
                "lite"
            } else {
                "offline"
            };
            fs::copy(base.join(edition).join(name), mixed.join(name)).unwrap();
        }
        assert!(published_pins(&mixed, tree, arch::BETA).is_err());
        let mut wrong = reference;
        wrong["tag"] = serde_json::json!(format!("v{}", arch::STABLE));
        fs::write(&manifest, serde_json::to_vec(&wrong).unwrap()).unwrap();
        assert!(published_pins(&base.join("lite"), tree, arch::BETA).is_err());
    }

    #[test]
    fn inline_sections_are_not_mirrorlist_users() {
        let include = "Include = /etc/pacman.d/mirrorlist";
        let entries = (0..3)
            .map(|i| format!("Server = https://{i}.example/$repo/os/$arch\n"))
            .collect::<String>();
        let conf = format!("[core]\n{include}\n[extra]\n{entries}");
        assert_eq!(count(&conf, &entries).unwrap()["core"], 3);
        assert!(count(
            &conf.replace(include, entries.lines().next().unwrap()),
            &entries
        )
        .is_err());
        assert!(count(&format!("{conf}\n[multilib]\n# {include}"), &entries).is_err());
    }
    #[test]
    fn prerelease_cannot_use_an_alias() {
        let valid = fetch::HOSTS
            .map(|h| format!("Server = https://{h}/repo/{}/x86_64", arch::BETA))
            .join("\n");
        assert_eq!(servers(&valid, arch::BETA, true, true).unwrap().len(), 3);
        let alias = valid.replace(&format!("{}/", arch::BETA), "");
        assert!(servers(&alias, arch::BETA, false, false).is_err());
        assert!(servers(&valid.replace(arch::BETA, arch::STABLE), arch::BETA, true, true).is_err());
        assert!(servers(
            &format!("{valid}\nServer = https://example.com"),
            arch::BETA,
            false,
            true
        )
        .is_err());
        assert!(servers("# disabled", arch::BETA, true, true).is_err());
        assert!(servers("# disabled", arch::BETA, true, false)
            .unwrap()
            .is_empty());
        assert_eq!(servers(&alias, arch::STABLE, true, true).unwrap().len(), 3);
        assert!(servers(&valid, arch::STABLE, true, true).is_err());
    }
}
