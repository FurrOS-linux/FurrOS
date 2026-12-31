//! Freeze the package transaction and verify it locally before granting
//! permission to modify a disk. Both the ISO and the network cache use pacstrap.
use crate::{cache, json, manifest, strings, transaction, Result, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
pub const OFFLINE: &str = "/usr/share/furros/offline-packages";
pub struct Scratch(pub PathBuf);
impl Scratch {
    pub fn new(parent: &Path) -> Result<Self> {
        if !cfg!(target_os = "linux") {
            return Err("Linux required");
        }
        let seed =
            fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|_| "missing kernel RNG")?;
        let path = parent.join(format!(".furros-{}", seed.trim()));
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut b = builder;
            b.mode(0o700);
            b
        };
        builder
            .create(&path)
            .map_err(|_| "cannot create private workspace")?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub fn capture(program: &str, args: &[&str]) -> Result<String> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|_| "cannot start package tool")?;
    if !out.status.success() {
        return Err("package command failed");
    }
    String::from_utf8(out.stdout).map_err(|_| "invalid package output")
}
pub fn config(repo: &str, cache: &str, multilib: bool) -> Result<String> {
    for path in [repo, cache] {
        if !path.starts_with('/')
            || !path
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/-._".contains(&c))
            || path.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err("invalid package location");
        }
    }
    let mut text=format!("[options]\nArchitecture = auto\nCheckSpace\nSigLevel = Required DatabaseOptional\nCacheDir = {cache}\n");
    for name in ["core", "extra", "multilib"] {
        if name != "multilib" || multilib {
            text += &format!("\n[{name}]\nServer = file://{repo}\n")
        }
    }
    Ok(text)
}
pub fn verify(targets: &Value, groups: &Value) -> Result<()> {
    let installed = capture(
        "/usr/bin/arch-chroot",
        &[transaction::ROOT, "pacman", "-Qq"],
    )?;
    let missing = cache::missing(
        &json!({"targets":targets,"groups":groups,"installed":installed.lines().collect::<Vec<_>>()}),
    )?;
    if missing != json!([]) {
        eprintln!("Missing packages: {missing}");
        return Err("installed system is missing packages");
    }
    Ok(())
}
pub struct Base {
    pub targets: Value,
    pub groups: Value,
    pub player: Option<&'static str>,
    multilib: bool,
    pub(super) total: usize,
    pub(super) work: Option<Scratch>,
    pub(super) target_cache: Option<Scratch>,
}
// Pacman's package count stops before its post-transaction work. In
// particular, building each kernel's initramfs can take minutes on an HDD.
fn post_hook(text: &str) -> Option<(u32, u32)> {
    let (progress, _) = text.trim_start().strip_prefix('(')?.split_once(") ")?;
    let (index, total) = progress.split_once('/')?;
    let index = index.trim().parse::<u32>().ok()?;
    let total = total.trim().parse::<u32>().ok()?;
    (index > 0 && index <= total).then_some((index, total))
}

fn preset(text: &str) -> Option<&'static str> {
    let (name, _) = text
        .trim_start()
        .strip_prefix("==> Building image from preset: /etc/mkinitcpio.d/")?
        .split_once(".preset:")?;
    crate::kernels::ALL.into_iter().find(|k| *k == name)
}

#[test]
fn post_hook_progress_uses_pacman_and_mkinitcpio_output() {
    assert_eq!(
        post_hook("( 1/30) Generating the configured locale..."),
        Some((1, 30))
    );
    assert_eq!(post_hook("(30/30) Updating ..."), Some((30, 30)));
    assert_eq!(post_hook("(0/0) Invalid"), None);
    assert_eq!(post_hook("(31/30) Invalid"), None);
    assert_eq!(post_hook("(foo)"), None);
    let sample = "==> Building image from preset: /etc/mkinitcpio.d/linux-lts.preset: 'default'";
    assert_eq!(preset(sample), Some("linux-lts"));
    assert_eq!(preset(&sample.replace("linux-lts", "other")), None);
}

impl Base {
    pub fn from_selection(selection: &Value) -> Result<Self> {
        let targets = &selection["targets"];
        let groups = &selection["groups"];
        let names = strings(targets)?;
        if names.len() > 4096 || !names.contains(&"linux") || !groups.is_object() {
            return Err("incomplete package transaction");
        }
        transaction::package_args(&json!({"packages":targets,"config":"/tmp/pacman-local.conf"}))?;
        for (k, v) in groups.as_object().unwrap() {
            if !names.contains(&k.as_str()) || strings(v)?.is_empty() {
                return Err("invalid package group");
            }
        }
        Ok(Self {
            targets: targets.clone(),
            groups: groups.clone(),
            player: None,
            multilib: selection["multilib"]
                .as_bool()
                .ok_or("missing multilib flag")?,
            total: 0,
            work: None,
            target_cache: None,
        })
    }
    pub fn prefetch(&mut self, english: bool, report: &mut impl Write) -> Result<()> {
        self.prefetch_at(OFFLINE, english, report)
    }
    pub fn prefetch_at(
        &mut self,
        repo: &str,
        english: bool,
        report: &mut impl Write,
    ) -> Result<()> {
        if self.work.is_some() {
            return Err("package transaction already prepared");
        }
        let work = Scratch::new(Path::new("/tmp"))?;
        let db = work.0.join("db");
        fs::create_dir(&db).map_err(|_| "cannot create package database")?;
        let conf = work.0.join("pacman-local.conf");
        fs::write(&conf, config(repo, repo, self.multilib)?)
            .map_err(|_| "cannot write local package configuration")?;
        let base = [
            "--config",
            conf.to_str().ok_or("invalid path")?,
            "--dbpath",
            db.to_str().ok_or("invalid path")?,
        ];
        let pacman = |args: &[&str], targets: &[&str]| {
            capture("/usr/bin/pacman", &[&base[..], args, targets].concat())
        };
        let _ = writeln!(
            report,
            "@@S download\n@@P 10.0 {}",
            if english {
                "Loading ISO package databases"
            } else {
                "Читаю базы пакетов ISO"
            }
        );
        pacman(&["-Sy", "--noconfirm"], &[])?;
        let names = strings(&self.targets)?;
        let raw = pacman(
            &[
                "-Sp",
                "--print-format",
                "FURROS-PACKAGE %f %h",
                "--noconfirm",
            ],
            &names,
        )?;
        let files = manifest::checksums(&json!(raw))?;
        let _ = writeln!(
            report,
            "@@P 20.0 {}",
            if english {
                "Verifying package checksums"
            } else {
                "Проверяю контрольные суммы пакетов"
            }
        );
        let status = cache::check(&json!({"files":files,"directory":repo}))?;
        if status["invalid"] != json!([]) {
            for name in strings(&status["invalid"])?.into_iter().take(20) {
                let _ = writeln!(report, "Missing or corrupt ISO package: {name}");
            }
            return Err("missing or corrupt ISO packages");
        }
        let _ = writeln!(
            report,
            "@@P 40.0 {}",
            if english {
                "Verifying package signatures"
            } else {
                "Проверяю подписи пакетов"
            }
        );
        pacman(&["-Sw", "--noconfirm"], &names)?;
        self.total = files.as_object().ok_or("invalid manifest")?.len();
        self.work = Some(work);
        Ok(())
    }
    pub fn install(&self, devices: &Value, english: bool, report: &mut impl Write) -> Result<()> {
        let dir = &self.work.as_ref().ok_or("package verification required")?.0;
        let request = json!({"config":dir.join("pacman-local.conf"),"packages":self.targets,"target":devices["target"]});
        let args = transaction::checked_args(&request)?;
        let title = if english {
            "Installing packages"
        } else {
            "Установка пакетов"
        };
        let start = if self.target_cache.is_some() {
            55.0
        } else {
            44.0
        };
        let _ = writeln!(report, "@@S packages\n@@P {start:.1} {title}");
        let mut proc = Command::new("/usr/bin/stdbuf")
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "cannot launch pacstrap")?;
        let reader = BufReader::new(proc.stdout.take().ok_or("missing pacstrap output")?);
        let mut count = 0usize;
        let mut hooks = false;
        let mut percent = 67.0;
        for line in reader.split(b'\n').map_while(|r| r.ok()) {
            let text = String::from_utf8_lossy(&line);
            if text.trim() == ":: Running post-transaction hooks..." {
                hooks = true;
            } else if hooks {
                if let Some((index, total)) = post_hook(&text) {
                    percent = 67.0 + 2.0 * f64::from(index) / f64::from(total);
                    let _ = writeln!(
                        report,
                        "@@P {percent:.1} Package configuration · {index}/{total}"
                    );
                } else if let Some(name) = preset(&text) {
                    let _ = writeln!(report, "@@P {percent:.1} Building initramfs · {name}");
                }
            } else if text.trim_start().starts_with("installing ") {
                count += 1;
                let pct = start
                    + (67.0 - start) * count.min(self.total) as f64 / self.total.max(1) as f64;
                let _ = writeln!(report, "@@P {pct:.1} {title} · {count}/{}", self.total);
            }
            let _ = writeln!(report, "pacstrap: {text}");
        }
        if !proc.wait().is_ok_and(|s| s.success()) {
            return Err("pacstrap failed");
        }
        verify(&self.targets, &self.groups)?;
        let root = Path::new(transaction::ROOT);
        let conf = root.join("etc/pacman.conf");
        if self.multilib {
            capture(
                "/usr/bin/sed",
                &["-i", r"/^#\[multilib\]/,+1 s/^#//", conf.to_str().unwrap()],
            )?;
        }
        capture(
            "/usr/bin/sed",
            &[
                "-i",
                r"s/^#Color/Color\nILoveCandy/",
                conf.to_str().unwrap(),
            ],
        )?;
        fs::copy(
            "/etc/pacman.d/mirrorlist",
            root.join("etc/pacman.d/mirrorlist"),
        )
        .map_err(|_| "cannot copy mirrorlist")?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_only() {
        let text = config(OFFLINE, OFFLINE, false).unwrap();
        assert!(text.contains("SigLevel = Required DatabaseOptional"));
        assert_eq!(text.matches("Server = file:///").count(), 2);
        assert!(config("/tmp/repo\nSigLevel = Never", OFFLINE, true).is_err());
        assert!(config(OFFLINE, "/tmp/../other", false).is_err());
    }
    #[test]
    fn no_disk_write_before_verification() {
        let mut s = json!({"targets":["linux","base"],"groups":{},"multilib":false});
        let tx = Base::from_selection(&s).unwrap();
        assert!(tx.install(&Value::Null, true, &mut Vec::new()).is_err());
        s["targets"] = json!(["linux", "--root"]);
        assert!(Base::from_selection(&s).is_err());
    }
}
