//! Privileged steps run with the transaction lock held and resources scoped to this job.
use super::{identity::Targets, storage, Result, Value};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const ROOT: &str = "/mnt/furros";
const UNIT: &str = "pacman-init.service";
// Only unattended installs may opt in through the plan. A person using
// the wizard must always see the decision before the first disk write.
fn confirm_deferred(
    plan: &Value,
    ask: &mut super::extras::Questions<'_>,
    out: &mut impl Write,
) -> Result<()> {
    if !ask.interactive {
        return if plan["allow_deferred_download"] == true {
            Ok(())
        } else {
            Err("download does not fit in Live; use Offline or explicitly allow_deferred_download before partitioning")
        };
    }
    ask.confirm_download(out, "continue", "В Live мало места. Пакеты будут скачаны после разметки. При обрыве сети установку придётся приостановить. Продолжить?")
}

pub struct Session {
    targets: Targets,
    plan: Value,
    base: Option<super::bootstrap::Base>,
    volumes: Option<super::volumes::Volumes>,
    devices: Option<Value>,
    gpu: Value,
    dry: bool,
    offline: bool,
    english: bool,
}
impl Session {
    pub fn new(plan: &Value, targets: Targets, dry: bool) -> Self {
        Self {
            targets,
            plan: plan.clone(),
            base: None,
            volumes: None,
            devices: None,
            gpu: Value::Null,
            dry,
            offline: plan["offline"] == true,
            english: plan["ui_lang"] == "en",
        }
    }
    // Keep ownership of all mounts until the final audit succeeds. This path
    // holds the installation lock until cleanup has completed.
    pub fn native_install(
        mut self,
        out: &mut impl Write,
        ask: &mut super::extras::Questions,
    ) -> Result<()> {
        #[cfg(target_os = "linux")]
        if super::ubuntu::active() {
            self.targets.check_space(&self.plan, 0)?;
            let prepared = super::ubuntu::prepare(&self.plan, out)?;
            self.before("release_previous_installation", out)?;
            let devices = self
                .partition(out)?
                .ok_or("missing Ubuntu volumes")?
                .clone();
            super::ubuntu::deploy(&self.plan, &devices, prepared, out)?;
            super::recovery::audited()?;
            self.volumes
                .as_mut()
                .ok_or("missing Ubuntu volumes")?
                .release()?;
            super::recovery::verified()?;
            writeln!(out, "@@S finish\n@@P 100.0 OK")
                .and_then(|_| out.flush())
                .map_err(|_| "cannot report verified installation")?;
            super::recovery::clear()?;
            return Ok(());
        }
        super::signed::media_key(Path::new(super::signed::REPO))?;
        use super::{installation_step::Step, json, network, readiness, resolution};
        let mut pending = None;
        let mut drivers = crate::drivers::Drivers::default();
        let multi = if self.offline {
            self.before("prepare", out)?;
            false
        } else {
            let multi = super::extras::multilib(&self.plan, "apps")?;
            network::prepare(multi, out)?;
            multi
        };
        let hw = readiness::hardware(&json!({"multilib":multi}));
        self.gpu = crate::drivers::initial_flags(&hw, self.offline);
        if self.offline {
            let selection = resolution::offline(&self.plan, &hw, out, &mut drivers, ask)?;
            self.base = Some(super::bootstrap::Base::from_selection(&selection)?);
            self.before("prefetch_base_packages", out)?;
        } else {
            let mut fresh = false;
            loop {
                let mut snapshot = network::Snapshot::new(multi)?;
                let (mut base, plan) =
                    resolution::online(&mut self.plan, &hw, &snapshot, ask, out)?;
                drivers = crate::drivers::Drivers::prepare(
                    Some(&plan),
                    &hw,
                    &mut base,
                    multi,
                    |names| snapshot.checked_plan(names),
                    ask,
                    out,
                )?;
                match snapshot.fetch(&mut base, None, out, ask) {
                    Err(network::STALE) if !fresh => {
                        network::download(&["-Syy", "--noconfirm"], false, out)?;
                        fresh = true;
                        continue;
                    }
                    Err(e) => return Err(e),
                    Ok(()) => (),
                }
                if snapshot.deferred {
                    pending = Some(snapshot)
                } else {
                    base.work = Some(snapshot.work)
                }
                self.base = Some(base);
                break;
            }
        }
        self.before("release_previous_installation", out)?;
        self.targets.check_space(
            &self.plan,
            pending.as_ref().map_or(0, |s| s.target_cache_bytes),
        )?;
        if pending.is_some() {
            confirm_deferred(&self.plan, ask, out)?;
        }
        let state = self.partition(out)?.ok_or("missing installation volumes")?;
        self.devices = Some(super::json!({"target":state["target"],"boot":state["boot"]}));
        if let Some(mut snapshot) = pending {
            let base = self.base.as_mut().ok_or("missing download plan")?;
            super::recovery::downloading()?;
            snapshot.fetch(base, self.devices.as_ref(), out, ask)?;
            super::recovery::completed(Step::Downloaded)?;
            base.work = Some(snapshot.work);
        }
        for (stage, checkpoint) in [
            ("install_packages", Step::Base),
            ("copy_furros_files", Step::Files),
            ("configure", Step::Configured),
            ("users", Step::Account),
            ("desktop_setup", Step::Session),
        ] {
            match self.before(stage, out) {
                Ok(true) => (),
                Ok(false) => return Err("missing native installation step"),
                Err("COSMIC autologin unavailable") if stage == "desktop_setup" => {
                    ask.skip(out, "COSMIC", "Autologin unavailable")?;
                    continue;
                }
                Err(e) => return Err(e),
            }
            super::recovery::completed(checkpoint)?;
            if stage == "copy_furros_files" {
                if let Some(player) = self.base.as_ref().and_then(|b| b.player) {
                    if let Err(e) = super::branding::install_archives(
                        Path::new(super::signed::REPO),
                        &[player],
                        false,
                    ) {
                        super::bootstrap::capture(
                            "/usr/bin/arch-chroot",
                            &[ROOT, "pacman", "-Dk"],
                        )?;
                        ask.skip(out, player, e)?;
                    }
                }
            }
            if stage == "copy_furros_files" {
                drivers.install(
                    self.base.as_mut().ok_or("missing packages")?,
                    &mut self.gpu,
                    ask,
                    out,
                )?;
            }
            if stage == "install_packages" && self.offline {
                super::extras::live(&mut self.plan, ask, out)?;
            }
        }
        super::aur::install(&mut self.plan, ask, out)?;
        let snapshots = super::extras::setup(
            &self.plan,
            self.devices.as_ref().ok_or("missing system root")?,
            out,
        )?;
        let grub = self.bootloader(snapshots, out)?;
        super::recovery::completed(Step::Loader)?;
        super::finish::audit(
            &self.plan,
            self.base.as_ref().ok_or("missing package plan")?,
            grub,
            self.devices.as_ref().ok_or("missing mounted target")?,
            out,
        )?;
        super::recovery::audited()?;
        self.volumes
            .as_mut()
            .ok_or("missing installation volumes")?
            .release()?;
        super::recovery::verified()?;
        writeln!(
            out,
            "@@P 100.0 {}",
            if self.english {
                "Done! Woof!"
            } else {
                "Готово! Гав!"
            }
        )
        .and_then(|_| out.flush())
        .map_err(|_| "cannot report verified installation")?;
        super::recovery::clear()?;
        Ok(())
    }
    pub fn bootloader(&self, snapshots: bool, report: &mut impl Write) -> Result<bool> {
        if self.dry {
            return Ok(true);
        }
        #[cfg(not(any(test, target_os = "linux")))]
        {
            let _ = (snapshots, report);
            Err("Linux required")
        }
        #[cfg(any(test, target_os = "linux"))]
        super::loader::install(
            &self.plan,
            self.volumes.as_ref().ok_or("missing boot devices")?,
            &self.targets,
            snapshots,
            report,
        )
    }
    pub fn preview(&mut self, out: &mut impl Write) -> Result<()> {
        use crate::json;
        if !self.dry {
            return Err("simulation requires dry run");
        }
        let _ = writeln!(out, "@@S prepare");
        let p = &self.plan;
        let selection = crate::packages::selected(
            &json!({"plan":p,"bundles":p.get("apps").cloned().unwrap_or(json!([])),"gpu":["mesa"],"bios":false}),
        )?;
        let _ = writeln!(
            out,
            "@@S download\n@@P 10.0 {} packages",
            crate::strings(&selection)?.len()
        );
        let state = self.partition(out)?.ok_or("missing simulated device")?;
        self.devices = Some(json!({"target":state["target"],"boot":state["boot"]}));
        self.gpu =
            json!({"drop_kms":false,"early_nvidia":false,"legacy_amdgpu":false,"nvidia":false});
        let _ = writeln!(out, "@@S packages\n@@P 55.0 pacstrap\n@@S branding");
        for stage in ["configure", "users", "desktop_setup"] {
            if !self.before(stage, out)? {
                return Err("invalid dry run");
            }
        }
        crate::boot::config(
            &json!({"uuid":"DRYRUN","encrypt":self.plan["encrypt"]==true,"kernel":self.plan["kernel"].as_str().unwrap_or("linux"),"shared":self.plan["mode"]!="whole","inside":self.plan["filesystem"]=="btrfs" && self.plan["encrypt"]!=true,"uefi":true,"fallback_exists":true}),
        )?;
        let _ = writeln!(
            out,
            "@@S extras\n@@S boot\n@@P 92.0 GRUB\n@@S finish\n@@P 100.0 OK"
        );
        Ok(())
    }
    pub fn partition(&mut self, report: &mut impl Write) -> Result<Option<&Value>> {
        self.volumes = super::volumes::create(&self.plan, &mut self.targets, self.dry, report)?;
        Ok(self.volumes.as_ref().map(|g| &g.state))
    }
    pub fn before(&mut self, stage: &str, report: &mut impl Write) -> Result<bool> {
        match stage {
            "prepare" if self.offline => {
                let _ = writeln!(report, "@@S prepare");
                let title = if self.english {
                    "Checking Arch Linux keys"
                } else {
                    "Проверяю ключи Arch Linux"
                };
                let _ = writeln!(report, "@@P 3.0 {title}");
                if !self.dry {
                    check_database(Path::new("/usr/share/furros/offline-packages"))?;
                    keyring(|elapsed| {
                        let _ = writeln!(report, "@@P 3.0 {title} · {elapsed} s");
                        let _ = report.flush();
                    })?;
                }
                Ok(true)
            }
            "prefetch_base_packages" if self.offline && !self.dry => {
                self.base
                    .as_mut()
                    .ok_or("missing package plan")?
                    .prefetch(self.english, report)?;
                Ok(true)
            }
            "install_packages" if self.base.is_some() && !self.dry => {
                self.base.as_ref().ok_or("missing package plan")?.install(
                    self.devices.as_ref().ok_or("missing installation target")?,
                    self.english,
                    report,
                )?;
                self.base.as_mut().unwrap().target_cache.take();
                Ok(true)
            }
            "copy_furros_files" if self.base.is_some() && !self.dry => {
                let base = self.base.as_ref().ok_or("missing packages")?;
                let dkms =
                    crate::strings(&base.targets)?.contains(&crate::kernels::ARCH_HEADERS[0]);
                super::branding::apply(
                    &self.plan,
                    self.devices.as_ref().ok_or("missing target")?,
                    dkms,
                    report,
                )?;
                Ok(true)
            }
            "release_previous_installation" => {
                if !self.dry {
                    self.targets.verify()?;
                    release_previous()?;
                }
                Ok(true)
            }
            "configure" if self.devices.is_some() && self.gpu.is_object() => {
                super::postinstall::configure_system(
                    &self.plan,
                    self.devices.as_ref().unwrap(),
                    &self.gpu,
                    self.dry,
                    report,
                )?;
                Ok(true)
            }
            "users" if self.devices.is_some() && self.gpu.is_object() => {
                super::postinstall::account(
                    &self.plan,
                    self.devices.as_ref().unwrap(),
                    self.dry,
                    report,
                )?;
                Ok(true)
            }
            "desktop_setup" if self.devices.is_some() && self.gpu.is_object() => {
                super::login::install(
                    &self.plan,
                    self.devices.as_ref().unwrap(),
                    &self.gpu,
                    self.dry,
                    report,
                )?;
                Ok(true)
            }
            "partition" => {
                self.targets.verify()?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }
}

fn check_database(root: &Path) -> Result<()> {
    if ["core.db", "extra.db"]
        .iter()
        .all(|file| root.join(file).is_file())
    {
        Ok(())
    } else {
        Err("Offline package databases missing")
    }
}

fn execute(name: &str, args: &[&str]) -> Result<std::process::Output> {
    Command::new(name)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "cannot run installation command")
}
fn checked(name: &str, args: &[&str]) -> Result<String> {
    let out = execute(name, args)?;
    if !out.status.success() {
        return Err("installation command failed");
    }
    String::from_utf8(out.stdout).map_err(|_| "invalid command output")
}

pub(super) fn keyring(progress: impl FnMut(u64)) -> Result<()> {
    wait_keyring(progress, checked, sleep, Instant::now)
}
fn wait_keyring(
    mut progress: impl FnMut(u64),
    mut checked: impl FnMut(&str, &[&str]) -> Result<String>,
    mut pause: impl FnMut(Duration),
    now: impl Fn() -> Instant,
) -> Result<()> {
    checked(
        "/usr/bin/timeout",
        &["15s", "/usr/bin/systemctl", "--no-block", "start", UNIT],
    )
    .map_err(|_| "cannot start pacman-init.service")?;
    let start = now();
    loop {
        let state = checked(
            "/usr/bin/timeout",
            &[
                "10s",
                "/usr/bin/systemctl",
                "show",
                "-p",
                "ActiveState",
                "--value",
                UNIT,
            ],
        )
        .map_err(|_| "cannot inspect pacman-init.service")?;
        let elapsed = now().duration_since(start).as_secs();
        if state.trim() == "active" {
            return Ok(());
        }
        if state.trim() == "failed" || elapsed >= 240 {
            return Err("pacman-init.service failed or timed out");
        }
        progress(elapsed);
        pause(Duration::from_secs(2))
    }
}
fn release_previous() -> Result<()> {
    for name in ["/mnt", ROOT] {
        match Path::new(name).symlink_metadata() {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if name == ROOT && e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("unsafe target mount directory"),
        }
    }
    super::recovery::check_detached()?;
    storage::prepare_mountpoint()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn download_after_partitioning_requires_explicit_consent() {
        let run = |plan, interactive, mut input: &[u8]| {
            let mut out = vec![];
            let mut ask = crate::extras::Questions {
                interactive,
                input: &mut input,
            };
            let result = confirm_deferred(&plan, &mut ask, &mut out);
            assert_eq!(out.starts_with(b"@@C "), interactive);
            result
        };
        let approved = json!({"allow_deferred_download":true});
        assert!(run(json!({}), false, b"").is_err());
        assert!(run(json!({"allow_deferred_download":false}), false, b"").is_err());
        assert!(run(json!({"allow_deferred_download":"true"}), false, b"").is_err());
        assert!(run(approved.clone(), false, b"").is_ok());
        assert!(run(approved.clone(), true, b"").is_err());
        assert!(run(approved, true, b"skip\n").is_err());
        assert!(run(json!({}), true, b"continue\n").is_ok());
    }
    #[test]
    fn dry_stages_never_change_mounts() {
        let mut output = vec![];
        let mut s = Session::new(&json!({"offline":true}), Targets::default(), true);
        assert!(s.before("prepare", &mut output).unwrap());
        assert!(s
            .before("release_previous_installation", &mut output)
            .unwrap());
        assert!(!s.before("partition", &mut output).unwrap());
        assert!(output.starts_with(b"@@S prepare\n"));
        assert!(!Session::new(&json!({}), Targets::default(), true)
            .before("prepare", &mut output)
            .unwrap());
    }
    #[test]
    fn offline_needs_both_databases() {
        let tmp = std::env::temp_dir().join(format!("furros-db-{}", std::process::id()));
        std::fs::create_dir(&tmp).unwrap();
        for f in ["core.db", "extra.db"] {
            assert!(check_database(&tmp).is_err());
            std::fs::write(tmp.join(f), b"test").unwrap();
        }
        assert!(check_database(&tmp).is_ok());
        std::fs::remove_dir_all(tmp).unwrap();
    }
}

#[test]
fn keyring_joins_the_live_service_or_stops() {
    for (state, expected) in [("active", true), ("failed", false), ("activating", false)] {
        let start = Instant::now();
        let delta = std::cell::Cell::new(Duration::ZERO);
        let mut calls = 0;
        let result = wait_keyring(
            |_| {},
            |program, args| {
                assert_eq!(program, "/usr/bin/timeout");
                assert_eq!(args.last(), Some(&UNIT));
                calls += 1;
                if calls == 1 {
                    assert!(args.contains(&"--no-block"));
                    return Ok(String::new());
                }
                assert!(args.contains(&"show"));
                Ok(if calls == 2 { "activating" } else { state }.to_string())
            },
            |t| delta.set(delta.get() + t),
            || start + delta.get(),
        );
        assert_eq!(result.is_ok(), expected);
        assert_eq!(calls, if state == "activating" { 122 } else { 3 });
    }
}
