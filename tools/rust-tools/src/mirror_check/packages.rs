//! Validate immutable files and mutable indexes across an update and its next refresh.
use super::{read, Endpoint, Request};
use crate::{
    arch, checkout, digest,
    inputs::{self, Pins},
    legacy_feeds::{self, APT, PACMAN},
};
use anyhow::{bail, ensure, Context, Result};

const PREVIOUS: [&str; 6] = [
    "1.0-beta.4.2",
    "1.0-beta.4.3",
    "1.0-beta.4.3.2",
    "1.0-beta.4.3.2.1",
    "1.0-beta.4.5",
    "rolling",
];

pub enum Channel<'a> {
    Legacy(Option<&'a str>),
    Stable,
    Candidate,
}

pub(super) struct Check {
    pub(super) path: String,
    pub(super) sha: String,
    pub(super) conditional: bool,
}
impl Check {
    pub(super) fn verify(&self, endpoint: &Endpoint) -> Result<()> {
        let response = read(
            endpoint,
            &self.path,
            Request::File {
                conditional: self.conditional,
            },
        )?;
        if self.conditional && response.status == 304 {
            bail!("304 would leave a stale pacman index. Disable If-Modified-Since for mutable pacman indexes.");
        }
        ensure!(response.status == 200, "HTTP {}", response.status);
        ensure!(!response.oversized, "File is too large");
        ensure!(
            response.body.as_file().metadata()?.len() > 0
                && digest(response.body.path())? == self.sha,
            "SHA-256 does not match the reviewed release"
        );
        if self.conditional && response.header("last-modified")?.is_some() {
            bail!("Last-Modified can cause libcurl to discard a fresh index even on HTTP 200. Remove it for mutable pacman indexes.");
        }
        Ok(())
    }
}

pub struct Plan {
    pub label: String,
    checks: Vec<Check>,
}
impl Plan {
    pub fn new(channel: Channel<'_>, metadata_only: bool) -> Result<Self> {
        let path = checkout().join(format!("tools/arch-inputs-{}.json", arch::BETA));
        Self::with_manifest(channel, metadata_only, &path)
    }

    fn with_manifest(
        channel: Channel<'_>,
        metadata_only: bool,
        candidate_path: &std::path::Path,
    ) -> Result<Self> {
        let mut checks = Vec::new();
        let mut add = |version: &str, files: &Pins, apt: bool| {
            let folder = if apt { "apt/amd64" } else { "x86_64" };
            let metadata = if apt { &APT } else { &PACMAN };
            let prefix = if version == "rolling" {
                "/repo".to_owned()
            } else {
                format!("/repo/{version}")
            };
            for (file, sha) in files {
                if metadata_only && !metadata.contains(&file.as_str()) {
                    continue;
                }
                let path = format!("{prefix}/{folder}/{file}");
                checks.push(Check {
                    path: path.clone(),
                    sha: sha.clone(),
                    conditional: false,
                });
                if !apt && arch::INDEXES.contains(&file.as_str()) {
                    checks.push(Check {
                        path,
                        sha: sha.clone(),
                        conditional: true,
                    });
                }
            }
        };
        let label = match channel {
            Channel::Legacy(rollout) => {
                let old = legacy_feeds::TARGET;
                let manifest = checkout().join(format!("tools/update-assets-{old}.json"));
                let (arch, ubuntu) = legacy_feeds::feed_pins(&inputs::read_manifest(&manifest)?)?;
                match rollout {
                    Some(previous) => {
                        ensure!(PREVIOUS.contains(&previous), "Unsupported previous channel");
                        if previous != "rolling" {
                            add(previous, &arch, false)
                        }
                        add("rolling", &arch, false);
                        previous.to_owned()
                    }
                    None => {
                        add(old, &arch, false);
                        add(old, &ubuntu, true);
                        old.to_owned()
                    }
                }
            }
            Channel::Stable | Channel::Candidate => {
                let stable = inputs::archived_inputs()?;
                let expected = inputs::pins(&stable["offline"]["files"])?;
                add(arch::STABLE, &expected, false);
                add("rolling", &expected, false);
                if matches!(channel, Channel::Candidate) {
                    ensure!(arch::version()? == arch::BETA, "Expected an Beta 5 checkout");
                    let candidate = inputs::read_manifest(candidate_path)
                        .context("Approved Beta 5 inventory required")?;
                    arch::validate(&candidate)?;
                    add(
                        arch::BETA,
                        &inputs::pins(&candidate["offline"]["files"])?,
                        false,
                    );
                    arch::BETA.to_owned()
                } else {
                    arch::STABLE.to_owned()
                }
            }
        };
        ensure!(!checks.is_empty(), "No mirror checks selected");
        Ok(Self { label, checks })
    }
    pub fn verify(&self, endpoint: &Endpoint) -> Result<usize> {
        super::require_curl(if endpoint.0.starts_with("https://") {
            "https"
        } else {
            "http"
        })?;
        for check in &self.checks {
            check.verify(endpoint).with_context(|| check.path.clone())?;
        }
        Ok(self.checks.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_46_and_every_followup_path() {
        for (subset, count) in [(true, 16), (false, 45)] {
            let plan = Plan::new(Channel::Legacy(None), subset).unwrap();
            assert_eq!(plan.checks.len(), count);
            assert!(plan
                .checks
                .iter()
                .all(|c| c.path.starts_with("/repo/1.0-beta.4.6/")));
            for path in PREVIOUS {
                let plan = Plan::new(Channel::Legacy(Some(path)), subset).unwrap();
                let n = if subset { 10 } else { 32 };
                assert_eq!(plan.checks.len(), if path == "rolling" { n } else { n * 2 });
                assert_eq!(
                    plan.checks
                        .iter()
                        .filter(|c| c.path.starts_with("/repo/x86_64/"))
                        .count(),
                    n
                );
                if path != "rolling" {
                    for i in 0..n {
                        let (a, b) = (&plan.checks[i], &plan.checks[n + i]);
                        assert_eq!(a.path.replace(&format!("/{path}/"), "/"), b.path);
                        assert_eq!(a.sha, b.sha);
                        assert_eq!(a.conditional, b.conditional);
                    }
                }
            }
        }
        assert!(Plan::new(Channel::Legacy(Some(arch::BETA)), true).is_err());
    }
    #[test]
    #[ignore = "requires signed-repositories.sh"]
    fn signed_candidate_paths() {
        let path = std::path::PathBuf::from(std::env::var_os("FURROS_TEST_REPOS").unwrap())
            .join(format!("native/arch-inputs-{}.json", arch::BETA));
        let manifest = inputs::read_manifest(&path).unwrap();
        let pins = inputs::pins(&manifest["offline"]["files"]).unwrap();
        for metadata in [false, true] {
            let stable = Plan::new(Channel::Stable, metadata).unwrap();
            let plan = Plan::with_manifest(Channel::Candidate, metadata, &path).unwrap();
            assert_eq!(plan.label, arch::BETA);
            let (deployed, upcoming) = plan.checks.split_at(stable.checks.len());
            for (known, probe) in stable.checks.iter().zip(deployed) {
                assert_eq!(known.path, probe.path);
                assert_eq!(known.conditional, probe.conditional);
                assert_eq!(known.sha, probe.sha);
            }
            let prefix = format!("/repo/{}/x86_64/", arch::BETA);
            for check in upcoming {
                let name = check.path.strip_prefix(&prefix).unwrap();
                assert_eq!(check.sha, pins[name]);
                assert!(!check.conditional || arch::INDEXES.contains(&name));
            }
            assert_eq!(
                upcoming.len(),
                if metadata { PACMAN.len() } else { pins.len() } + arch::INDEXES.len()
            );
            assert!(upcoming.iter().any(|probe| {
                probe.path.ends_with("/furros.db")
                    && !deployed.iter().any(|old| old.sha == probe.sha)
            }));
            eprintln!(
                "{} probes for stable, rolling and Beta 5, metadata only: {metadata}",
                plan.checks.len()
            );
        }
    }
    #[test]
    fn stable_pins_are_independent_of_the_checkout() {
        let plan = Plan::new(Channel::Stable, true).unwrap();
        assert_eq!(plan.label, arch::STABLE);
        assert_eq!(plan.checks.len(), 20);
        for i in 0..10 {
            assert!(plan.checks[i]
                .path
                .starts_with("/repo/1.0-beta.4.7/x86_64/"));
            assert!(plan.checks[i + 10].path.starts_with("/repo/x86_64/"));
            assert_eq!(plan.checks[i].sha, plan.checks[i + 10].sha);
        }
        let manifest = checkout().join(format!("tools/arch-inputs-{}.json", arch::BETA));
        if !manifest.is_file() {
            assert!(Plan::new(Channel::Candidate, true).is_err());
        }
    }
}
