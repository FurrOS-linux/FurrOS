//! Windows front end for the Arch desktop route. The user can authorize
//! only a verified local image, a fixed destination and one explicit action.
use super::*;
use crate::{
    channel,
    nousb::{assess, inventory},
    windows::{confirm, decode, encode, native_x64, query, wide, worker_code},
};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, Prefix};
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::ERROR_CANCELLED, Storage::FileSystem::GetDriveTypeW,
    System::WindowsProgramming::DRIVE_FIXED, UI::Shell::IsUserAnAdmin,
};
const STAGED: u32 = 410;
const RESTARTING: u32 = 411;
const UNCERTAIN: u32 = 412;
const RECOVERY: u32 = 413;
const BACKUP: u32 = 414;
const BLOCKED: u32 = 2;
const IMAGES: &str = if cfg!(feature = "full-kit") {
    r"C:\FurrOS-Beta5"
} else {
    r"C:\FurrOS"
};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Prepare,
    Restart,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    action: Action,
    lang: String,
    size: u64,
    digest: String,
    source: PathBuf,
}

fn pins() -> Result<Bundle<'static>> {
    ensure!(native_x64(), "The Arch desktop requires an x86-64 PC");
    static CHANNEL: OnceLock<Option<channel::Channel>> = OnceLock::new();
    let channel = CHANNEL
        .get_or_init(|| channel::bundled().ok())
        .as_ref()
        .context("Missing channel")?;
    Bundle::reviewed(
        channel,
        include_bytes!(concat!(env!("OUT_DIR"), "/arch.efi")),
    )
}

fn destination() -> Result<Destination> {
    let bytes = query(include_str!("target.ps1"), 20, 8192)?;
    let (volume, boot) = esp::decode(&bytes)?;
    let loaders = PathBuf::from(format!(r"\\?\Volume{{{volume}}}\EFI\{EFI_DIR}"));
    stage::plain(loaders.parent().context("Missing EFI directory")?, true)?;
    Ok(Destination {
        images: IMAGES.into(),
        loaders,
        boot,
    })
}

fn source(path: &Path) -> Result<PathBuf> {
    fn fixed(path: &Path) -> Result<()> {
        ensure!(
            path.is_absolute()
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("iso")),
            "Expected a local ISO"
        );
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            anyhow::bail!("Missing drive")
        };
        let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
            anyhow::bail!("Not a local drive")
        };
        let drive = wide(format!(r"{}:\", char::from(drive)));
        ensure!(
            unsafe { GetDriveTypeW(drive.as_ptr()) } == DRIVE_FIXED,
            "Only fixed local storage is supported"
        );
        stage::plain(path, false)
    }
    fixed(path)?;
    let resolved = path.canonicalize()?;
    fixed(&resolved)?;
    Ok(resolved)
}

fn elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}
fn compatible(size: u64, preview: bool) -> bool {
    let report = assess(&inventory(), Some(size));
    (preview || report.elevated == Some(true))
        && allowed(&report, preview, || {
            query(include_str!("plain.ps1"), 20, 128).is_ok_and(|v| v.trim_ascii() == b"PlainNTFS")
        })
}

/// This runs on a separate read-only thread. A negative result leaves the
/// regular USB and ISO actions available regardless of Windows disk state.
pub fn offer(path: &Path, size: u64, digest: &str) -> Result<bool> {
    let pins = pins()?;
    ensure!(
        pins.hash(size)? == digest && source(path)?.metadata()?.len() == size,
        "Unexpected Live image"
    );
    let dir = Path::new(IMAGES);
    Ok(stage::available(dir, &pins)?
        && compatible(size, true)
        && (!elevated() || !stage::present(&destination()?.loaders)? || stage::present(dir)?))
}
fn confirmation(job: &Job) -> Result<bool> {
    let ui: serde_json::Value = serde_json::from_str(include_str!("../../qt/live.json"))?;
    let t = |key: &str| ui[key][&job.lang].as_str().context("Missing translation");
    let (title, details) = match job.action {
        Action::Prepare => (
            t("prepare")?,
            format!("{}\n\n{}", t("stage")?.replace(r"C:\FurrOS", IMAGES), t("replace")?),
        ),
        Action::Restart => (t("restart")?, t("one")?.to_owned()),
    };
    let label = format!(
        "FurrOS Live  ·  {:.2} GiB\nSHA-256  {}\n\n{details}\n\n{title}?",
        job.size as f64 / 1073741824.,
        job.digest
    );
    Ok(confirm("FurrOS Downloader · Live", &label))
}

fn perform(encoded: &str) -> Result<u32> {
    ensure!(elevated(), "Administrator confirmation is required");
    let job: Job = decode(encoded)?;
    let pins = pins()?;
    ensure!(
        pins.hash(job.size)? == job.digest,
        "Image outside this channel"
    );
    let source = source(&job.source)?;
    ensure!(source.metadata()?.len() == job.size, "The ISO has changed");
    if !confirmation(&job)? {
        return Ok(ERROR_CANCELLED);
    }
    let dest = destination()?;
    let recheck = || {
        ensure!(
            compatible(job.size, false) && destination()? == dest,
            "Windows disk state changed"
        );
        Ok(())
    };
    recheck()?;
    match job.action {
        Action::Prepare => Ok(
            match stage::prepare(&source, job.size, &dest, &pins, recheck)? {
                stage::Staged::Ready => STAGED,
                stage::Staged::BackupRemains => BACKUP,
            },
        ),
        Action::Restart => {
            let _lease = stage::verify(&dest, &pins, Some(job.size))?;
            recheck()?;
            let mut fw = firmware::System::acquire()?;
            Ok(
                match schedule::restart(&mut fw, &dest.boot, firmware::reboot) {
                    Ok(()) => RESTARTING,
                    Err(err) if err.is::<RecoveryIncomplete>() => RECOVERY,
                    Err(_) => UNCERTAIN,
                },
            )
        }
    }
}

pub fn run_worker(encoded: &str) -> i32 {
    let code = match perform(encoded) {
        Ok(code) => code,
        Err(err) if err.is::<RecoveryIncomplete>() => RECOVERY,
        Err(_) => BLOCKED,
    };
    code as i32
}
pub fn launch(
    action: Action,
    lang: String,
    path: PathBuf,
    size: u64,
    digest: String,
) -> Result<&'static str> {
    let job = Job {
        action,
        lang,
        source: path,
        size,
        digest,
    };
    let params = format!("--live-worker {}", encode(&job)?);
    let code = worker_code(&params)?;
    Ok(match (action, code) {
        (Action::Prepare, STAGED) => "ready",
        (Action::Prepare, BACKUP) => "backup",
        (Action::Restart, RESTARTING) => "restarting",
        (_, ERROR_CANCELLED) => "cancelled",
        (_, BLOCKED) => "blocked",
        (_, RECOVERY) => "recovery",
        (_, UNCERTAIN) | (Action::Restart, _) => "uncertain",
        _ => "failed",
    })
}
