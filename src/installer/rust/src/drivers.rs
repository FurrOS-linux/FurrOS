//! Match DKMS drivers to every selected kernel. A partially installed driver
//! must be removed before falling back to the in-kernel alternative.
use crate::{
    bootstrap::{capture, verify, Base},
    branding,
    extras::Questions,
    json, nvidia, strings,
    transaction::{self, ROOT},
    Result, Value,
};
use std::{fs, io::Write, path::Path};
#[derive(Default)]
pub struct Drivers {
    nvidia: Option<nvidia::Set>,
    wifi: bool,
}
fn kernels(p: &Value) -> Vec<&str> {
    let mut list = vec!["linux"];
    if let Some(k @ ("linux-lts" | "linux-zen")) = p["kernel"].as_str() {
        list.push(k)
    }
    list
}
fn chroot(args: &[&str]) -> Result<String> {
    capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat())
}
fn compiled(module: &str, kernels: &[&str], retry: bool) -> Result<usize> {
    let mut built = std::collections::BTreeSet::new();
    for dir in fs::read_dir(Path::new(ROOT).join("usr/lib/modules"))
        .map_err(|_| "missing kernel modules directory")?
    {
        let dir = dir.map_err(|_| "invalid kernel directory")?;
        let Ok(pkg) = fs::read_to_string(dir.path().join("pkgbase")) else {
            continue;
        };
        if !kernels.contains(&pkg.trim()) {
            continue;
        }
        let found = || {
            fs::read_dir(dir.path().join("updates/dkms")).is_ok_and(|items| {
                items.flatten().any(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.strip_prefix(module)
                        .is_some_and(|s| matches!(s, ".ko" | ".ko.gz" | ".ko.xz" | ".ko.zst"))
                        && entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
                })
            })
        };
        if retry && !found() {
            let release = dir.file_name();
            let _ = chroot(&[
                "dkms",
                "autoinstall",
                "-k",
                release.to_str().ok_or("invalid kernel release")?,
            ]);
        }
        if found() {
            built.insert(pkg.trim().to_owned());
        }
    }
    Ok(built.len())
}
fn remove(names: &[&str], base: &mut Base) -> Result<()> {
    let installed = chroot(&["pacman", "-Qq"])?;
    let remove: Vec<_> = installed.lines().filter(|s| names.contains(s)).collect();
    if !remove.is_empty() {
        chroot(&[&["pacman", "-R", "--noconfirm"][..], &remove].concat())?;
    }
    chroot(&["pacman", "-Dk"])?;
    base.targets
        .as_array_mut()
        .ok_or("missing package plan")?
        .retain(|v| !v.as_str().is_some_and(|s| names.contains(&s)));
    verify(&base.targets, &base.groups)
}
impl Drivers {
    pub fn prepare(
        p: &Value,
        hw: &Value,
        base: &mut Base,
        multi: bool,
        check: impl Fn(&[&str]) -> Result<()>,
        ask: &mut Questions,
        out: &mut impl Write,
    ) -> Result<Self> {
        let mut result = Self::default();
        let offline = p["offline"] == true;
        let headers: Vec<_> = kernels(p)
            .iter()
            .map(|name| format!("{name}-headers"))
            .collect();
        let mut extend = |deps: &Value| -> Result<()> {
            let mut list = strings(&base.targets)?;
            for name in headers.iter().map(String::as_str).chain(strings(deps)?) {
                if !list.contains(&name) {
                    list.push(name)
                }
            }
            transaction::package_args(&json!({"config":"/tmp/pacman-local.conf","packages":list}))?;
            check(&list)?;
            base.targets = json!(list);
            Ok(())
        };
        if hw["nvidia"] == "legacy" {
            let _ = writeln!(out, "@@P 5.0 NVIDIA 580xx");
            match nvidia::resolve(multi, offline).and_then(|set| {
                extend(&set.dependencies)?;
                Ok(set)
            }) {
                Ok(set) => result.nvidia = Some(set),
                Err(e) => ask.skip(out, "NVIDIA 580xx", &format!("{e}. Fallback: nouveau."))?,
            }
        }
        if !offline && hw["broadcom"].as_array().is_some_and(|a| !a.is_empty()) {
            match extend(&json!(["broadcom-wl-dkms"])) {
                Ok(()) => result.wifi = true,
                Err(e) => ask.skip(out, "Broadcom Wi-Fi", e)?,
            }
        }
        Ok(result)
    }
    pub fn install(
        &self,
        p: &Value,
        base: &mut Base,
        flags: &mut Value,
        ask: &mut Questions,
        out: &mut impl Write,
    ) -> Result<()> {
        if let Some(set) = &self.nvidia {
            let _ = writeln!(out, "@@P 72.0 NVIDIA 580xx");
            let kernel = p["kernel"].as_str().unwrap_or("linux");
            let result = branding::install_archives(set.path(), &set.names, false).and_then(|_| {
                if compiled("nvidia", &[kernel], false)? == 0 {
                    return Err("NVIDIA DKMS module missing");
                }
                Ok(())
            });
            if let Err(e) = result {
                remove(&set.names, base)?;
                ask.skip(out, "NVIDIA 580xx", &format!("{e}. Fallback: nouveau."))?;
            } else {
                flags["nvidia"] = json!(true);
                flags["drop_kms"] = json!(true);
                flags["early_nvidia"] = json!(true);
            }
        }
        if self.wifi {
            let _ = writeln!(out, "@@P 73.0 Broadcom Wi-Fi");
            let selected = kernels(p);
            let count = compiled("wl", &selected, true)?;
            if count == 0 {
                remove(&["broadcom-wl-dkms"], base)?;
                ask.skip(out,"Broadcom Wi-Fi","DKMS build failed. Connect via Ethernet and run sudo furros-drivers --install.")?;
            } else if count != selected.len() {
                let _ = writeln!(out, "@@W Broadcom module available for only some kernels.");
            }
        }
        Ok(())
    }
}
#[test]
fn headers_for_each_kernel() {
    assert_eq!(
        kernels(&json!({"kernel":"linux-lts"})),
        vec!["linux", "linux-lts"]
    );
    assert_eq!(kernels(&json!({"kernel":"linux"})), vec!["linux"]);
}
