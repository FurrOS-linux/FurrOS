//! Match DKMS drivers to every installed kernel. A partially installed driver
//! must be removed before falling back to the in-kernel alternative.
use crate::{
    bootstrap::{capture, verify, Base},
    branding,
    extras::Questions,
    json,
    kernel_modules::{check_kernels, NVIDIA_MODULES},
    kernels, nvidia, strings,
    transaction::{self, ROOT},
    Result, Value,
};
#[cfg(test)]
use std::fs;
use std::{io::Write, path::Path};
#[derive(Default)]
pub struct Drivers {
    nvidia: Option<nvidia::Set>,
    wifi: bool,
}
pub fn initial_flags(hw: &Value, offline: bool) -> Value {
    // Offline starts with the in-kernel driver. Set NVIDIA flags only after
    // verifying the optional 580xx modules. Radeon support applies to both editions.
    json!({
        "legacy_amdgpu": hw["modprobe"].get("20-furros-amdgpu.conf").is_some(),
        "nvidia": !offline && hw["nvidia"] == "open",
        "early_nvidia": !offline && hw["early_kms"].as_array().is_some_and(|a| !a.is_empty()),
        "drop_kms": !offline && hw["drop_kms"] == true,
    })
}
pub fn needs_headers(hw: &Value, offline: bool) -> bool {
    hw["nvidia"] == "legacy"
        || (!offline
            && (hw["nvidia"] == "open" || hw["broadcom"].as_array().is_some_and(|a| !a.is_empty())))
}
fn chroot(args: &[&str]) -> Result<String> {
    capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat())
}
fn compiled(required: &[&str], kernels: &[&str]) -> Result<usize> {
    let modules = Path::new(ROOT).join("usr/lib/modules");
    check_kernels(&modules, required, kernels, |release| {
        let _ = chroot(&["dkms", "autoinstall", "-k", release]);
    })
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
        online_plan: Option<&str>,
        hw: &Value,
        base: &mut Base,
        multi: bool,
        check: impl Fn(&[&str]) -> Result<String>,
        ask: &mut Questions,
        out: &mut impl Write,
    ) -> Result<Self> {
        let mut result = Self::default();
        let offline = online_plan.is_none();
        let mut extend = |deps: &Value, nvidia: Option<&nvidia::Set>| -> Result<()> {
            let mut list = strings(&base.targets)?;
            for name in kernels::ARCH_HEADERS.into_iter().chain(strings(deps)?) {
                if !list.contains(&name) {
                    list.push(name)
                }
            }
            transaction::package_args(&json!({"config":"/tmp/pacman-local.conf","packages":list}))?;
            let plan = check(&list)?;
            if let Some(set) = nvidia {
                set.check_xorg(&plan)?;
            }
            base.targets = json!(list);
            Ok(())
        };
        if hw["nvidia"] == "legacy" {
            let _ = writeln!(out, "@@P 5.0 NVIDIA 580xx");
            let legacy = online_plan
                .map(nvidia::check_lite)
                .transpose()
                .and_then(|_| nvidia::resolve(multi, offline))
                .and_then(|set| {
                    extend(&set.dependencies, Some(&set))?;
                    Ok(set)
                });
            match legacy {
                Ok(set) => result.nvidia = Some(set),
                Err(e) => ask.skip(out, "NVIDIA 580xx", &format!("{e}. Fallback: nouveau."))?,
            }
        }
        if !offline && hw["broadcom"].as_array().is_some_and(|a| !a.is_empty()) {
            match extend(&json!(["broadcom-wl-dkms"]), None) {
                Ok(()) => result.wifi = true,
                Err(e) => ask.skip(out, "Broadcom Wi-Fi", e)?,
            }
        }
        Ok(result)
    }
    pub fn install(
        &self,
        base: &mut Base,
        flags: &mut Value,
        ask: &mut Questions,
        out: &mut impl Write,
    ) -> Result<()> {
        let selected = kernels::ALL;
        if flags["nvidia"] == true && compiled(&NVIDIA_MODULES, &selected)? != selected.len() {
            remove(
                &[
                    "nvidia-open-dkms",
                    "nvidia-utils",
                    "nvidia-settings",
                    "lib32-nvidia-utils",
                    "nvidia-prime",
                ],
                base,
            )?;
            flags["nvidia"] = json!(false);
            flags["drop_kms"] = json!(false);
            flags["early_nvidia"] = json!(false);
            ask.skip(
                out,
                "NVIDIA",
                "Incomplete NVIDIA DKMS modules for one or more kernels. Fallback: nouveau.",
            )?;
        }
        if let Some(set) = &self.nvidia {
            let _ = writeln!(out, "@@P 72.0 NVIDIA 580xx");
            let result = branding::install_archives(set.path(), &set.names, false).and_then(|_| {
                if compiled(&NVIDIA_MODULES, &selected)? != selected.len() {
                    return Err("Incomplete NVIDIA DKMS modules for one or more kernels");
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
            let count = compiled(&["wl"], &selected)?;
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
fn lite_declines_unverified_driver_before_download_and_keeps_the_base_plan() {
    for reply in ["skip\n", "cancel\n"] {
        let mut input = reply.as_bytes();
        let mut questions = Questions {
            input: &mut input,
            interactive: true,
        };
        let mut out = Vec::new();
        let names = json!(["linux", "sddm"]);
        let mut base = Base::from_selection(&json!({
            "targets": names, "groups": {}, "multilib": true
        }))
        .unwrap();
        let result = Drivers::prepare(
            Some("sddm\nxorg-server x-server X-ABI-VIDEODRV_VERSION=28.0"),
            &json!({"nvidia":"legacy","broadcom":[]}),
            &mut base,
            true,
            |_| panic!("must not resolve extra packages"),
            &mut questions,
            &mut out,
        );
        let output = String::from_utf8(out).unwrap();
        assert!(output.contains("has not been verified"));
        assert!(output.contains("Fallback: nouveau."));
        assert_eq!(names, base.targets);
        if reply.starts_with("skip") {
            assert!(result.unwrap().nvidia.is_none());
            assert!(output.contains("@@W NVIDIA 580xx: "));
        } else {
            assert!(result.is_err());
            assert!(!output.contains("@@W"));
        }
    }
}

#[test]
fn headers_follow_the_driver_and_edition() {
    for offline in [false, true] {
        assert!(needs_headers(&json!({"nvidia":"legacy"}), offline));
        assert_eq!(needs_headers(&json!({"nvidia":"open"}), offline), !offline);
        assert_eq!(
            needs_headers(&json!({"broadcom":["Broadcom"]}), offline),
            !offline
        );
        assert!(!needs_headers(
            &json!({"nvidia":"nouveau","broadcom":[]}),
            offline
        ));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn dkms_checks_all_modules_per_kernel_before_fallback() {
    let temp = crate::bootstrap::Scratch::new(&std::env::temp_dir()).unwrap();
    let pkg = |release: &str, name: &str| {
        let dir = temp.0.join(release);
        let dkms = dir.join("updates/dkms");
        fs::create_dir_all(&dkms).unwrap();
        fs::write(dir.join("pkgbase"), name).unwrap();
        fs::write(dkms.join("nvidia.ko.zst"), "driver").unwrap();
        dkms
    };
    let stock = pkg("7.3.6-arch1-2", "linux");
    let lts = pkg("6.1-lts", "linux-lts");
    pkg("other", "linux-zen");
    assert!(!crate::kernel_modules::complete(&stock, &NVIDIA_MODULES));
    for dir in [&stock, &lts] {
        fs::write(dir.join("nvidia-modeset.ko.xz"), "driver").unwrap();
        fs::write(dir.join("nvidia_uvm.ko.gz"), "driver").unwrap();
    }
    fs::write(stock.join("nvidia_drm.ko"), "driver").unwrap();
    fs::write(lts.join("nvidia-drm.ko.zst"), "").unwrap();
    fs::write(lts.join("nvidia-drm.ko.backup"), "old").unwrap();
    let selected = ["linux", "linux-lts"];
    let mut attempts = Vec::new();
    let count = check_kernels(&temp.0, &NVIDIA_MODULES, &selected, |v| {
        attempts.push(v.to_owned())
    });
    assert_eq!(count, Ok(1));
    assert_eq!(attempts, ["6.1-lts"]);
    let count = check_kernels(&temp.0, &NVIDIA_MODULES, &selected, |v| {
        assert_eq!(v, "6.1-lts");
        fs::write(lts.join("nvidia-drm.ko.zst"), "driver").unwrap();
    });
    assert_eq!(count, Ok(2));
    fs::write(stock.join("wl.ko"), "wifi").unwrap();
    assert_eq!(
        check_kernels(&temp.0, &["wl"], &["linux"], |_| panic!()),
        Ok(1)
    );
}
