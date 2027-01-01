//! Windows USB-free installation for the reviewed Arch channel.
//! The normal desktop runs from RAM. Preparation does not resize partitions,
//! change paging, edit BootOrder or reboot. Booting is a separate choice.
use crate::nousb::{Report, State};
use anyhow::{anyhow, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::PathBuf;

mod esp;
#[cfg(all(windows, feature = "windows-live"))]
mod firmware;
#[cfg(all(windows, feature = "windows-live"))]
mod native;
mod schedule;
mod stage;
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Working,
    Confirm,
    CheckSystem,
    CheckSource,
    CheckExisting,
    CopyImage,
    FlushImage,
    WriteLoader,
    VerifyImage,
    RecheckSystem,
    CheckBackup,
    Rollback,
    Schedule,
}
type LiveProgress<'a> = dyn FnMut(Phase, u64, u64) + 'a;

#[cfg(all(windows, feature = "windows-live"))]
pub use native::{launch, offer, run_worker, Action};
#[cfg(test)]
mod tests;

#[derive(Debug)]
struct RecoveryIncomplete(String);
impl fmt::Display for RecoveryIncomplete {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for RecoveryIncomplete {}
fn recovery(cause: anyhow::Error, why: &str) -> anyhow::Error {
    anyhow!(RecoveryIncomplete(format!("{why}: {cause:#}")))
}

/// Unmeasured conditions may offer a second, elevated check, never an
/// automatic go-ahead. Both staging and reboot need a fresh positive result.
fn allowed(report: &Report, preview: bool, plain_ntfs: impl FnOnce() -> bool) -> bool {
    let mut needs_proof = false;
    if report.checks.is_empty() {
        return false;
    }
    for c in &report.checks {
        if c.state == State::Pass || c.key == "unallocated" {
            continue;
        }
        if c.state == State::Unknown {
            if preview && (c.key == "encryption" || report.elevated != Some(true)) {
                continue;
            }
            if c.key == "encryption" {
                needs_proof = true;
                continue;
            }
        }
        return false;
    }
    !needs_proof || plain_ntfs()
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Destination {
    images: PathBuf,
    loaders: PathBuf,
    boot: esp::Target,
}

const MARKER: &[u8] = b"11111111-2222-3333-4444-555555555555";
const TEMPLATE_HASH: &str = include_str!("live/template.sha256");
// The pre-release portable kit must coexist with already staged Live files.
const EFI_DIR: &str = if cfg!(feature = "beta-pair") { "FurrOS-Beta" } else { "FurrOS-Live" };
const ISO_NAME: &str = "live.iso";
const EFI_NAME: &str = "live.efi";

struct Bundle<'a> {
    pins: Vec<(u64, &'a str)>,
    template: &'a [u8],
}

fn unique_offset(bytes: &[u8], needle: &[u8]) -> Result<usize> {
    let mut found = bytes
        .windows(needle.len())
        .enumerate()
        .filter(|(_, part)| *part == needle);
    let at = found.next().context("Missing Live placeholder")?.0;
    ensure!(found.next().is_none(), "Ambiguous Live placeholder");
    Ok(at)
}
impl<'a> Bundle<'a> {
    fn reviewed(channel: &'a crate::channel::Channel, template: &'a [u8]) -> Result<Self> {
        ensure!(
            matches!(channel.tag(), "v1.0-beta.4.7" | "v1.0-beta.4.7-rc2" | "v1.0-beta5"),
            "Not a Live Arch channel"
        );
        let expected = if cfg!(feature = "beta-pair") && channel.tag() == "v1.0-beta5" {
            include_str!("live/kit.sha256")
        } else {
            TEMPLATE_HASH
        };
        ensure!(
            template.len() == 720896
                && format!("{:x}", Sha256::digest(template)) == expected.trim(),
            "Unrecognized Live template"
        );
        let pins = channel
            .images()
            .values()
            .map(|pin| (pin.length, pin.sha256.as_str()))
            .collect();
        let data = Self { pins, template };
        data.loader(esp::Guid::parse(std::str::from_utf8(MARKER)?)?)?;
        Ok(data)
    }
    fn hash(&self, size: u64) -> Result<&str> {
        self.pins
            .iter()
            .find(|p| p.0 == size)
            .map(|p| p.1)
            .context("Not a pinned ISO length")
    }
    fn loader(&self, windows: esp::Guid) -> Result<Vec<u8>> {
        let prefix = b"copytoram=y ";
        let key = b"furros_keep_windows=$fid";
        let at = unique_offset(self.template, key)?;
        ensure!(
            at >= prefix.len() && &self.template[at - prefix.len()..at] == prefix,
            "Expected Live RAM mode"
        );
        let id = unique_offset(self.template, MARKER)?;
        let mut out = self.template.to_vec();
        out[at..at + key.len()].fill(b' ');
        out[id..id + MARKER.len()].copy_from_slice(windows.to_string().as_bytes());
        Ok(out)
    }
}
