//! The CLI plan is also consumed by the installer. Keep its JSON unchanged and
//! attach facts about the running system only to the human-readable report.
use super::{messages, ARCH, UBUNTU};
use furros_system_tools::capture;
use regex::Regex;
use serde_json::Value;
use std::{collections::HashSet, fmt::Write, path::Path, process::Command, sync::LazyLock};

static TRANSLATIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../hardware_messages.json")).expect("hardware messages")
});

#[cfg(test)]
pub(super) fn has_translation(key: &str) -> bool {
    TRANSLATIONS.get(key).is_some()
}

pub(super) fn pci() -> String {
    capture(Command::new("lspci").env("LC_ALL", "C").arg("-nnk"), 8).unwrap_or_default()
}

pub(super) fn inventory(ubuntu: bool) -> Option<HashSet<String>> {
    let output = if ubuntu {
        capture(
            Command::new("dpkg-query").env("LC_ALL", "C").args([
                "-W",
                r"-f=${Package}\t${Architecture}\t${db:Status-Status}\n",
            ]),
            8,
        )
    } else {
        capture(Command::new("pacman").env("LC_ALL", "C").arg("-Qq"), 8)
    }?;
    parse_packages(&output, ubuntu)
}

// A false "nothing installed" result would offer to reinstall every driver.
fn parse_packages(output: &str, ubuntu: bool) -> Option<HashSet<String>> {
    let mut names = HashSet::new();
    for row in output.lines() {
        let name = if ubuntu {
            let mut fields = row.split('\t');
            let (name, arch, state) = (fields.next()?, fields.next()?, fields.next()?);
            if fields.next().is_some() || arch.is_empty() || state.is_empty() {
                return None;
            }
            if !matches!(arch, "amd64" | "all") || state != "installed" {
                continue;
            }
            name
        } else {
            row
        };
        if name.is_empty() || name.contains(char::is_whitespace) {
            return None;
        }
        names.insert(name.to_owned());
    }
    (!names.is_empty()).then_some(names)
}

pub(super) fn kernels(db: Option<&HashSet<String>>, ubuntu: bool) -> Vec<&'static str> {
    let choices = if ubuntu { UBUNTU } else { ARCH };
    let mut found: Vec<_> = choices
        .iter()
        .copied()
        .filter(|&pkg| db.is_some_and(|db| db.contains(pkg)))
        .collect();
    if found.is_empty() {
        found.push(choices[0]);
    }
    found
}

// Bind the active driver to the same PCI device. "Kernel modules" is only
// the list of candidates, and a GPU's audio function has its own driver.
fn bindings(pci: &str) -> Vec<(&str, Option<&str>)> {
    let class = Regex::new(r" \[(?:03[0-9a-fA-F]{2}|0280)\]: ").unwrap();
    let mut devices = Vec::new();
    let mut lines = pci.lines().peekable();
    while let Some(header) = lines.next() {
        if header.starts_with(char::is_whitespace) || !class.is_match(header) {
            continue;
        }
        let Some((address, _)) = header.split_once(' ') else {
            continue;
        };
        let mut active = None;
        while let Some(detail) = lines.next_if(|line| line.starts_with(char::is_whitespace)) {
            if let Some(name) = detail.trim().strip_prefix("Kernel driver in use: ") {
                active = Some(name.trim()).filter(|s| !s.is_empty());
            }
        }
        devices.push((address, active));
    }
    devices
}

fn temporary_root(cmdline: &str, live: bool) -> bool {
    live || cmdline
        .split_whitespace()
        .any(|arg| arg == "systemd.volatile=overlay")
}

fn lang_index(lang: &str) -> usize {
    ["ru", "en", "de", "pl", "es"]
        .iter()
        .position(|v| *v == lang)
        .unwrap_or(1)
}

pub(super) fn show(
    pci: &str,
    db: Option<&HashSet<String>>,
    plan: &Value,
    packages: &[String],
    ubuntu: bool,
) -> i32 {
    let temporary = temporary_root(
        &std::fs::read_to_string("/proc/cmdline").unwrap_or_default(),
        Path::new("/run/archiso").exists() || Path::new("/usr/share/furros/ubuntu-live").exists(),
    );
    let (body, ok) = render(
        pci,
        db,
        plan,
        packages,
        ubuntu,
        messages::session(""),
        temporary,
    );
    print!("{body}");
    i32::from(!ok)
}

fn render(
    pci: &str,
    db: Option<&HashSet<String>>,
    plan: &Value,
    packages: &[String],
    ubuntu: bool,
    language: &str,
    temporary: bool,
) -> (String, bool) {
    let index = lang_index(language);
    let tr = |key: &str| {
        TRANSLATIONS[key][index]
            .as_str()
            .expect("translated hardware message")
    };
    let mut body = String::new();
    let mut missing = vec![];
    let mut present = vec![];
    if let Some(db) = db {
        for p in packages {
            if db.contains(p) {
                present.push(p.as_str());
            } else {
                missing.push(p.as_str());
            }
        }
    }
    let pci_ok = !pci.trim().is_empty();
    if !pci_ok {
        writeln!(body, "! {}", tr("pci_unavailable")).unwrap();
    }
    if db.is_none() {
        writeln!(body, "! {}", tr("unreadable")).unwrap();
    } else if pci_ok {
        if !missing.is_empty() {
            writeln!(body, "{} · {}", tr("missing"), missing.join(" ")).unwrap();
        } else if plan["missing_driver"] != true {
            writeln!(body, "{}", tr("complete")).unwrap();
        }
        if !present.is_empty() {
            writeln!(body, "{} · {}", tr("present"), present.join(" ")).unwrap();
        }
    }
    for (address, driver) in bindings(pci) {
        writeln!(
            body,
            "{} · {address} · {}",
            tr("active"),
            driver.unwrap_or(tr("unknown"))
        )
        .unwrap();
    }
    if !pci_ok {
        return (body, false);
    }
    if temporary {
        writeln!(body, "{}", tr("temporary")).unwrap();
    }
    writeln!(body, "\n{}", tr("plan")).unwrap();
    for note in plan["notes"].as_array().unwrap() {
        let text = tr(note[1].as_str().unwrap())
            .replace("{0}", note[2][0].as_str().unwrap_or(""))
            .replace("{1}", note[2][1].as_str().unwrap_or(""));
        writeln!(body, "{} {text}", if note[0] == "warn" { "!" } else { "·" }).unwrap();
    }
    if missing
        .iter()
        .any(|p| matches!(*p, "broadcom-wl-dkms" | "bcmwl-kernel-source"))
    {
        writeln!(body, "{}", tr("wifi")).unwrap();
    }
    let Some(db) = db else { return (body, false) };
    if plan["missing_driver"] == true {
        return (body, false);
    }
    if !ubuntu {
        if !temporary && plan["nvidia"] == "legacy" {
            writeln!(
                body,
                "{} · furros-drivers --nvidia-legacy",
                tr("legacy_install")
            )
            .unwrap();
        }
        if plan["modprobe"].as_object().is_some_and(|m| {
            m.keys()
                .any(|name| !Path::new("/etc/modprobe.d").join(name).exists())
        }) {
            writeln!(body, "{}", tr("amd")).unwrap();
        }
        if (plan["nvidia"] == "legacy" || plan["nvidia"] == "nouveau")
            && db.contains("nvidia-utils")
            && !db.contains("nvidia-580xx-utils")
        {
            writeln!(body, "! {}", tr("conflict")).unwrap();
        }
    }
    if !temporary && !missing.is_empty() {
        writeln!(body, "\n{} · sudo furros-drivers --install", tr("install")).unwrap();
    }
    (body, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{plan, Platform};
    const VBOX: &str = "00:02.0 VGA [0300]: VMware SVGA II Adapter [15ad:0405]\n\tKernel driver in use: vmwgfx\n\tKernel modules: vmwgfx\n";
    const HYBRID: &str = "00:02.0 VGA [0300]: Intel [8086:1111]\n\tKernel driver in use: i915\n01:00.0 3D [0302]: NVIDIA Corporation GA106 [GeForce RTX 3060] [10de:2503]\n\tKernel modules: nouveau, nvidia\n01:00.1 Audio [0403]: NVIDIA Audio [10de:1033]\n\tKernel driver in use: snd_hda_intel\n02:00.0 Network [0280]: Broadcom [14e4:4365]\n\tKernel driver in use: brcmfmac\n";

    fn packages(p: &Value) -> Vec<String> {
        p["packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn vbox_report_leads_with_the_single_missing_package() {
        let p = plan(
            VBOX,
            Platform {
                virt: "oracle",
                kernels: &["linux-lts"],
                ..Platform::default()
            },
            |_| false,
        );
        let installed = parse_packages(
            "mesa\nvulkan-icd-loader\nmesa-utils\nvulkan-swrast\n",
            false,
        );
        let (body, ok) = render(
            VBOX,
            installed.as_ref(),
            &p,
            &packages(&p),
            false,
            "en",
            false,
        );
        assert!(ok);
        let mut lines = body.lines();
        assert_eq!(
            lines.next(),
            Some("Missing recommended packages · virtualbox-guest-utils")
        );
        assert_eq!(
            lines.next(),
            Some("Already installed · mesa vulkan-icd-loader mesa-utils vulkan-swrast")
        );
        assert_eq!(
            lines.next(),
            Some("Kernel driver in use · 00:02.0 · vmwgfx")
        );
        assert!(!body.contains(['й', 'в', 'а', 'е', 'о', 'р']));
        assert!(body.contains("sudo furros-drivers --install"));
    }

    #[test]
    fn active_drivers_ignore_candidates_and_separate_pci_functions() {
        assert_eq!(
            bindings(HYBRID),
            vec![
                ("00:02.0", Some("i915")),
                ("01:00.0", None),
                ("02:00.0", Some("brcmfmac"))
            ]
        );
        let p = plan(
            HYBRID,
            Platform {
                multi: true,
                laptop: true,
                finger: true,
                kernels: &["linux-lts"],
                ..Platform::default()
            },
            |_| false,
        );
        let mut pk = packages(&p);
        pk.push("broadcom-wl-dkms".into());
        let installed = parse_packages("linux-lts\nmesa\n", false);
        let (body, ok) = render(HYBRID, installed.as_ref(), &p, &pk, false, "en", false);
        assert!(ok);
        assert!(body.contains("01:00.0 · unknown"));
        assert!(body.contains("02:00.0 · brcmfmac"));
        assert!(body.contains("Ethernet or USB"));
        assert!(body.contains("prime-run support"));
        assert!(!body.contains("snd_hda_intel"));
    }

    #[test]
    fn no_reinstall_offer_on_failures_or_complete_install() {
        let p = plan(
            VBOX,
            Platform {
                virt: "oracle",
                ..Platform::default()
            },
            |_| false,
        );
        let pk = packages(&p);
        let (body, ok) = render(VBOX, None, &p, &pk, false, "en", false);
        assert!(!ok && body.contains("Could not check installed packages"));
        assert!(!body.contains("Missing") && !body.contains("--install"));
        let db = pk.iter().cloned().collect();
        let (body, ok) = render("", Some(&db), &p, &pk, false, "en", false);
        assert!(!ok && !body.contains("installed") && !body.contains("--install"));
        let (body, ok) = render(VBOX, Some(&db), &p, &pk, false, "en", false);
        assert!(ok && body.contains("All recommended packages are installed."));
        assert!(!body.contains("--install"));
    }

    #[test]
    fn live_and_snapshot_do_not_offer_an_install_command() {
        assert!(temporary_root("", true));
        assert!(temporary_root("rw systemd.volatile=overlay quiet", false));
        assert!(!temporary_root(
            "rw unrelated=systemd.volatile=overlay",
            false
        ));
        let gpu = "01:00.0 VGA [0300]: NVIDIA [10de:1c81]";
        let p = plan(gpu, Platform::default(), |_| false);
        let installed = parse_packages("mesa\n", false);
        let (body, ok) = render(
            gpu,
            installed.as_ref(),
            &p,
            &packages(&p),
            false,
            "en",
            true,
        );
        assert!(ok && body.contains("temporary session"));
        assert!(!body.contains("--install") && !body.contains("--nvidia-legacy"));
    }

    #[test]
    fn package_status_excludes_residual_config_and_foreign_libraries() {
        assert!(parse_packages("", false).is_none());
        assert!(parse_packages("mesa 1.2\n", false).is_none());
        assert!(parse_packages("mesa\ti386\tinstalled\n", true).is_none());
        assert!(parse_packages("mesa\tamd64\n", true).is_none());
        let db = parse_packages("mesa\tamd64\tinstalled\nmesa2\ti386\tinstalled\nx11\tall\tinstalled\nold\tamd64\tconfig-files\n", true).unwrap();
        assert_eq!(db, HashSet::from(["mesa".to_owned(), "x11".to_owned()]));
        let d = parse_packages("linux-lts\nlinux-cachyos\nlinux-zen-headers\n", false);
        assert_eq!(kernels(d.as_ref(), false), ["linux-lts", "linux-cachyos"]);
    }

    #[test]
    fn all_hardware_messages_have_five_translations_and_preserve_arguments() {
        for (key, values) in TRANSLATIONS.as_object().unwrap() {
            assert_eq!(
                values.as_array().unwrap().len(),
                messages::SUPPORTED.len(),
                "{key}"
            );
            for lang in messages::SUPPORTED {
                let text = values[lang_index(lang)].as_str().unwrap();
                assert!(!text.trim().is_empty(), "{lang} · {key}");
                for token in ["{0}", "{1}"] {
                    assert_eq!(
                        key.matches(token).count(),
                        text.matches(token).count(),
                        "{text}"
                    );
                }
            }
        }
        let installed = parse_packages("mesa\n", false);
        for lang in messages::SUPPORTED {
            for ubuntu in [false, true] {
                let p = plan(
                    HYBRID,
                    Platform {
                        multi: true,
                        laptop: true,
                        finger: true,
                        ubuntu,
                        ..Platform::default()
                    },
                    |_| true,
                );
                let (body, ok) = render(
                    HYBRID,
                    installed.as_ref(),
                    &p,
                    &packages(&p),
                    ubuntu,
                    lang,
                    false,
                );
                assert!(ok && !body.contains("{0}") && !body.contains("{1}"));
                assert_eq!(
                    body.chars().any(|c| ('а'..='я').contains(&c)),
                    lang == "ru",
                    "{lang} {body}"
                );
            }
        }
    }
}
