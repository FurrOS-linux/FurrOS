//! Read-only wizard checks. No privilege elevation or changes to mirrorlist.
use super::{json, Value};
use std::{collections::HashSet, fs, process::Command};

fn candidates(text: &str) -> Vec<String> {
    let mut list = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "Server" {
            continue;
        }
        let value = value.split('#').next().unwrap_or("").trim();
        let Some((host, path)) = value
            .strip_prefix("https://")
            .and_then(|v| v.split_once('/'))
        else {
            continue;
        };
        if host.is_empty()
            || host.contains(['@', '$'])
            || value.contains('?')
            || value.contains(char::is_whitespace)
            || !path.contains("$repo")
        {
            continue;
        }
        let url = format!(
            "{}/extra.db",
            value
                .trim_end_matches('/')
                .replace("$repo", "extra")
                .replace("$arch", std::env::consts::ARCH)
        );
        if !list.contains(&url) {
            list.push(url)
        }
    }
    list
}

fn responds(url: &str) -> bool {
    Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--location",
            "--max-redirs",
            "2",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "2",
            "--max-time",
            "4",
            "--range",
            "0-1023",
            "--max-filesize",
            "1024",
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code} %{size_download}",
            "--",
            url,
        ])
        .output()
        .is_ok_and(|r| r.status.success() && r.stdout == b"206 1024")
}
fn ubuntu_candidates(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        if words.next() != Some("deb") {
            continue;
        }
        let Some(base) = words.next() else { continue };
        if words.next() != Some("resolute")
            || base.contains(['@', '?', '#', '$', '[', ']', '{', '}'])
        {
            continue;
        }
        if !base.starts_with("https://") && !base.starts_with("http://") {
            continue;
        }
        let url = format!("{}/dists/resolute/InRelease", base.trim_end_matches('/'));
        if !urls.contains(&url) {
            urls.push(url);
        }
        if urls.len() == 3 {
            break;
        }
    }
    // Keep in sync with fetch_with_fallback in ubuntu/target.sh.
    let fallback = "https://archive.ubuntu.com/ubuntu/dists/resolute/InRelease".to_string();
    if !urls.contains(&fallback) {
        urls.push(fallback);
    }
    urls
}

fn ubuntu_responds(url: &str) -> bool {
    // A portal's HTTP 200 page is not a mirror. APT itself verifies the
    // signatures of these indexes during the pre-partition fetch.
    Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--location",
            "--max-redirs",
            "2",
            "--proto",
            "=https,http",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "3",
            "--max-time",
            "7",
            "--max-filesize",
            "2097152",
            "--",
            url,
        ])
        .output()
        .is_ok_and(|r| r.status.success() && looks_like_release(&r.stdout))
}

fn looks_like_release(data: &[u8]) -> bool {
    data.starts_with(b"-----BEGIN PGP SIGNED MESSAGE-----")
        && data
            .split(|b| *b == b'\n')
            .any(|line| line == b"Codename: resolute")
        && data
            .windows(b"-----BEGIN PGP SIGNATURE-----".len())
            .any(|v| v == b"-----BEGIN PGP SIGNATURE-----")
}

pub fn online() -> bool {
    if super::ubuntu::active() {
        let tasks: Vec<_> =
            ubuntu_candidates(&fs::read_to_string("/etc/apt/sources.list").unwrap_or_default())
                .into_iter()
                .map(|u| std::thread::spawn(move || ubuntu_responds(&u)))
                .collect();
        return tasks.into_iter().any(|t| t.join().unwrap_or(false));
    }
    let mut urls = candidates(&fs::read_to_string("/etc/pacman.d/mirrorlist").unwrap_or_default());
    if urls.len() > 8 {
        let rest = urls.split_off(2);
        // Keep the preferred mirrors and sample across the entire list.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        for i in 0..6 {
            urls.push(rest[(seed + i * rest.len() / 6) % rest.len()].clone())
        }
    }
    let tasks: Vec<_> = urls
        .into_iter()
        .map(|u| std::thread::spawn(move || responds(&u)))
        .collect();
    tasks.into_iter().any(|t| t.join().unwrap_or(false))
}

fn pci(line: &str) -> Option<(&str, &str, u16, &str)> {
    let (prefix, body) = line.split_once("]: ")?;
    let class = prefix.rsplit_once('[')?.1;
    let (name, id) = body.rsplit_once(" [")?;
    let (vendor, device) = id.split_once(']')?.0.split_once(':')?;
    if class.len() != 4 || vendor.len() != 4 || device.len() != 4 {
        return None;
    }
    Some((
        class,
        vendor,
        u16::from_str_radix(device, 16).ok()?,
        name.trim(),
    ))
}

fn family(id: u16) -> u8 {
    match id {
        0x1e00.. => 2,
        0x1340.. => 1,
        _ => 0,
    }
}
fn describe(text: &str, laptop: bool, finger: bool) -> Value {
    describe_for(text, laptop, finger, super::ubuntu::active())
}

fn describe_for(text: &str, laptop: bool, finger: bool, ubuntu: bool) -> Value {
    let devices: Vec<_> = text.lines().filter_map(pci).collect();
    let cards: Vec<_> = devices
        .iter()
        .copied()
        .filter(|x| x.0.starts_with("03"))
        .collect();
    let families: HashSet<_> = cards
        .iter()
        .filter(|x| x.1 == "10de")
        .map(|x| family(x.2))
        .collect();
    let mixed = families.len() > 1;
    let mut notes = Vec::new();
    if mixed && !ubuntu {
        notes.push(json!(["warn","Для установленных карт NVIDIA нужны разные ветки драйвера. Для установки использую nouveau.",[]]))
    }
    for &(_, vendor, id, name) in &cards {
        let (level, key) = match vendor {
            "10de" if ubuntu => (
                "warn",
                "{0}: проверь драйвер NVIDIA в Ubuntu после установки.",
            ),
            "10de" if mixed => continue,
            "10de" => match family(id) {
                2 => (
                    "ok",
                    "{0}: открытые модули NVIDIA доступны при установке через сеть.",
                ),
                1 => (
                    "warn",
                    "{0}: проверю NVIDIA 580 с Xorg. Запасной драйвер — Nouveau.",
                ),
                _ => ("warn", "{0}: свободный драйвер nouveau для старой NVIDIA."),
            },
            "1002" => ("ok", "{0}: драйвер AMD зависит от поколения карты."),
            "8086" => ("ok", "{0}: драйвер Intel"),
            _ => ("ok", "{0}: стандартный драйвер"),
        };
        let model = name
            .rsplit_once('[')
            .and_then(|(_, m)| m.strip_suffix(']'))
            .filter(|m| *m != "AMD/ATI")
            .unwrap_or(name);
        let brand = match vendor {
            "10de" => "NVIDIA",
            "1002" => "AMD",
            "8086" => "Intel",
            _ => "",
        };
        let shown = if model.to_lowercase().contains(&brand.to_lowercase()) {
            model.to_owned()
        } else {
            format!("{brand} {model}")
        };
        notes.push(json!([level, key, [shown]]))
    }
    if laptop
        && !ubuntu
        && families.len() == 1
        && families.contains(&2)
        && cards.iter().any(|x| matches!(x.1, "8086" | "1002"))
    {
        notes.push(json!([
            "ok",
            "Две видеокарты. Для prime-run нужен установленный драйвер NVIDIA.",
            []
        ]))
    }
    if finger {
        notes.push(json!([
            "ok",
            "Обнаружено USB-устройство, которое может быть сканером отпечатков. Совместимость проверь после установки.",
            []
        ]))
    }
    for (class, vendor, id, name) in devices {
        if is_wireless(class, vendor, id) {
            notes.push(json!([
                "warn",
                "{0}: для Broadcom Wi-Fi может потребоваться установка драйвера через сеть.",
                [name]
            ]))
        }
    }
    if cards.is_empty() {
        notes.push(json!([
            "warn",
            "Видеокарту определить не удалось, поставлю универсальный драйвер",
            []
        ]))
    }
    Value::Array(notes)
}
fn is_wireless(class: &str, vendor: &str, id: u16) -> bool {
    class == "0280"
        && vendor == "14e4"
        && matches!(
            id,
            0x4311
                | 0x4312
                | 0x4727
                | 0x4328
                | 0x432b
                | 0x4353
                | 0x4357
                | 0x4358
                | 0x4359
                | 0x4331
                | 0x43b1
                | 0x43a0
                | 0x4365
        )
}
fn detect() -> (String, bool, bool) {
    let text = super::inventory::output("lspci", &["-nn"]).unwrap_or_default();
    let laptop = fs::read_to_string("/sys/class/dmi/id/chassis_type")
        .map(|s| matches!(s.trim(), "8" | "9" | "10" | "14" | "31" | "32"))
        .unwrap_or_else(|_| {
            fs::read_dir("/sys/class/power_supply")
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("BAT"))
        });
    let finger = fs::read_dir("/sys/bus/usb/devices")
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let read = |s| fs::read_to_string(e.path().join(s)).unwrap_or_default();
            match read("idVendor").trim() {
                "06cb" | "27c6" | "138a" | "147e" | "10a5" | "1c7a" | "08ff" | "2808" => true,
                "04f3" => read("idProduct").starts_with("0c"),
                _ => false,
            }
        });
    (text, laptop, finger)
}
pub fn notes() -> Value {
    let (text, laptop, finger) = detect();
    describe(&text, laptop, finger)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ubuntu_uses_live_archives_and_rejects_captive_portals() {
        let urls = ubuntu_candidates("deb http://local/ubuntu/ resolute main\ndeb http://local/ubuntu resolute main\ndeb https://private@invalid/ resolute main\ndeb file:/media resolute main\ndeb https://mirror resolute-security main\n# deb https://invalid resolute main");
        assert_eq!(
            urls,
            [
                "http://local/ubuntu/dists/resolute/InRelease",
                "https://archive.ubuntu.com/ubuntu/dists/resolute/InRelease"
            ]
        );
        assert!(!looks_like_release(b"<html>Login</html>"));
        assert!(!looks_like_release(
            b"-----BEGIN PGP SIGNED MESSAGE-----\nCodename: noble\n-----BEGIN PGP SIGNATURE-----"
        ));
        assert!(looks_like_release(b"-----BEGIN PGP SIGNED MESSAGE-----\nCodename: resolute\n-----BEGIN PGP SIGNATURE-----"));
    }
    #[test]
    fn only_package_mirrors() {
        let v=candidates("Server = http://bad/$repo\nServer=https://u@bad/$repo\nServer = https://m/$repo/os/$arch/ # ok\nServer=https://m/$repo/os/$arch\n#Server=https://bad/$repo\nServer=https://bad/no");
        assert_eq!(
            v,
            vec![format!(
                "https://m/extra/os/{}/extra.db",
                std::env::consts::ARCH
            )]
        )
    }
    #[test]
    fn pascal_is_a_candidate_not_an_installation_promise() {
        let gp107 = "VGA [0300]: NVIDIA [GeForce GTX 1050] [10de:1c81]";
        let notes = describe_for(gp107, false, false, false);
        assert_eq!(notes[0][0], "warn");
        assert_eq!(notes[0][2][0], "NVIDIA GeForce GTX 1050");
        let text = notes[0][1].as_str().unwrap();
        assert!(text.contains("Xorg") && text.contains("Nouveau") && text.contains("580"));
        let ubuntu = describe_for(gp107, false, false, true);
        assert!(ubuntu[0][1].as_str().unwrap().contains("Ubuntu"));
        assert!(!ubuntu.to_string().contains("580"));
    }

    #[test]
    fn old_radeon_and_broadcom_do_not_promise_modules() {
        let notes = describe_for(
            "VGA [0300]: ATI [1002:68e0]\nWiFi [0280]: Broadcom [14e4:4365]",
            false,
            true,
            false,
        );
        assert_eq!(notes.as_array().unwrap().len(), 3);
        assert_eq!(notes[2][0], "warn");
        for name in ["amdgpu", "DKMS", "fprintd"] {
            assert!(!notes.to_string().contains(name));
        }
    }

    #[test]
    fn laptop_and_wifi() {
        let n=describe_for("VGA [0300]: NVIDIA Corporation [GeForce RTX 3060] [10de:2503] (rev a1)\nGPU [0380]: Intel [8086:1111]\nWiFi [0280]: Broadcom [14e4:4365]",true,true,false);
        assert_eq!(n[0][2][0], "NVIDIA GeForce RTX 3060");
        assert_eq!(n.as_array().unwrap().len(), 5);
        assert!(n[2][1].as_str().unwrap().contains("prime-run"))
    }
    #[test]
    fn mixed_cards() {
        let n = describe(
            "VGA [0300]: A [10de:2503]\nVGA [0300]: B [10de:1340]",
            false,
            false,
        );
        assert_eq!(n[0][0], "warn");
        assert_eq!(n.as_array().unwrap().len(), 1);
        assert_eq!(describe("", false, false)[0][0], "warn")
    }
}
fn drivers(text: &str, laptop: bool, finger: bool, virt: &str, options: &Value) -> Value {
    let multi = options["multilib"] == true;
    let mut result = json!({"nvidia":null,"drop_kms":false,"early_kms":[],"broadcom":[]});
    let notes = describe(text, laptop, finger);
    let cards: Vec<_> = text
        .lines()
        .filter_map(pci)
        .filter(|x| x.0.starts_with("03"))
        .collect();
    let families: HashSet<_> = cards
        .iter()
        .filter(|x| x.1 == "10de")
        .map(|x| family(x.2))
        .collect();
    let mut packages = vec!["mesa", "vulkan-icd-loader", "mesa-utils"];
    if multi {
        packages.extend(["lib32-mesa", "lib32-vulkan-icd-loader"])
    }
    for &(_, vendor, id, name) in &cards {
        match vendor {
            "10de" => {
                let family = if families.len() > 1 { 0 } else { family(id) };
                if family == 2 {
                    packages.push("nvidia-open-dkms");
                    packages.extend(crate::kernels::ARCH_HEADERS);
                    packages.extend(["nvidia-utils", "nvidia-settings"]);
                    if multi {
                        packages.push("lib32-nvidia-utils")
                    }
                    result["nvidia"] = json!("open");
                    result["early_kms"] =
                        json!(["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"]);
                    result["drop_kms"] = json!(true);
                } else {
                    packages.push("vulkan-nouveau");
                    if multi {
                        packages.push("lib32-vulkan-nouveau")
                    }
                    result["nvidia"] = json!("nouveau");
                    if family == 1 {
                        let mut repo = crate::kernels::ARCH_HEADERS.to_vec();
                        repo.extend(["nvidia-580xx-dkms", "nvidia-580xx-utils"]);
                        if multi {
                            repo.push("lib32-nvidia-580xx-utils")
                        }
                        result["repo_packages"] = json!(repo);
                        result["repo_card"] = json!(name);
                        result["nvidia"] = json!("legacy");
                    }
                }
            }
            "1002" => {
                packages.push("vulkan-radeon");
                if multi {
                    packages.push("lib32-vulkan-radeon")
                }
                // LTS is installed even when another kernel boots by default.
                if crate::kernels::ALL.contains(&"linux-lts") {
                    result["modprobe"] =
                        json!({"20-furros-amdgpu.conf":crate::configure::AMDGPU_LTS});
                }
            }
            "8086" => {
                packages.extend(["vulkan-intel", "intel-media-driver", "libva-intel-driver"]);
                if multi {
                    packages.push("lib32-vulkan-intel")
                }
            }
            _ => {}
        }
    }
    if result["nvidia"] != "open"
        && !packages
            .iter()
            .any(|s| matches!(*s, "vulkan-radeon" | "vulkan-intel" | "vulkan-nouveau"))
    {
        packages.push("vulkan-swrast");
        if multi {
            packages.push("lib32-vulkan-swrast")
        }
    }
    // nvidia-prime depends on nvidia-utils, which would blacklist nouveau
    // even if the separately signed 580xx package set had to be skipped.
    if result["nvidia"] == "open" && laptop && cards.iter().any(|x| matches!(x.1, "8086" | "1002"))
    {
        packages.push("nvidia-prime")
    }
    if finger {
        packages.push("fprintd")
    }
    let wifi: Vec<_> = text
        .lines()
        .filter_map(pci)
        .filter(|x| is_wireless(x.0, x.1, x.2))
        .map(|x| x.3)
        .collect();
    result["broadcom"] = json!(wifi);
    match virt {
        "oracle" => packages.push("virtualbox-guest-utils"),
        "kvm" | "qemu" => packages.extend(["qemu-guest-agent", "spice-vdagent"]),
        "vmware" => packages.push("open-vm-tools"),
        "microsoft" => packages.push("hyperv"),
        _ => {}
    }
    let mut seen = HashSet::new();
    packages.retain(|name| seen.insert(*name));
    result["packages"] = json!(packages);
    result["notes"] = notes;
    result
}
pub fn hardware(options: &Value) -> Value {
    let (text, laptop, finger) = detect();
    let virt = super::inventory::output("systemd-detect-virt", &["--vm"]).unwrap_or_default();
    drivers(&text, laptop, finger, &virt, options)
}
#[cfg(test)]
mod hardware_tests {
    use super::*;
    #[test]
    fn hybrid_lts() {
        let d = drivers(
            "GPU [0300]: NVIDIA [10de:2503]\nGPU [0300]: AMD [1002:1111]\nWiFi [0280]: Broadcom [14e4:4365]",
            true,
            true,
            "",
            &json!({"multilib":true,"kernel":"linux-lts"}),
        );
        let p = super::super::strings(&d["packages"]).unwrap();
        for name in [
            "nvidia-open-dkms",
            "linux-lts-headers",
            "linux-headers",
            "lib32-vulkan-radeon",
            "nvidia-prime",
            "fprintd",
        ] {
            assert!(p.contains(&name))
        }
        assert_eq!(d["broadcom"], json!(["Broadcom"]));
        assert!(d["modprobe"].is_object());
        assert_eq!(d["drop_kms"], true);
    }
    #[test]
    fn all_kernel_choices_cover_nvidia_dkms() {
        for kernel in crate::kernels::ALL {
            for (id, field) in [("10de:2503", "packages"), ("10de:1c81", "repo_packages")] {
                let pci = format!("GPU [0300]: NVIDIA [{id}]");
                let hw = drivers(&pci, false, false, "", &json!({"kernel":kernel}));
                let packages = crate::strings(&hw[field]).unwrap();
                for name in crate::kernels::ARCH_HEADERS {
                    assert!(packages.contains(&name));
                }
                assert!(!packages.contains(&crate::kernels::CACHY_HEADERS));
                if field == "packages" {
                    assert!(packages.contains(&"nvidia-open-dkms"));
                    assert!(!packages.contains(&"nvidia-open"));
                }
            }
        }
    }
    #[test]
    fn lts_graphics_options_follow_the_installed_kernels_in_both_editions() {
        let pci = "GPU [0300]: AMD [1002:6798]\nGPU [0300]: NVIDIA [10de:2503]";
        for kernel in crate::kernels::ALL {
            let hw = drivers(pci, true, false, "", &json!({"kernel":kernel}));
            for offline in [true, false] {
                let flags = crate::drivers::initial_flags(&hw, offline);
                assert_eq!(flags["legacy_amdgpu"], true);
                assert_eq!(flags["nvidia"], !offline);
                assert_eq!(flags["early_nvidia"], !offline);
                assert_eq!(flags["drop_kms"], !offline);
            }
        }
        let intel = drivers(
            "GPU [0300]: Intel [8086:1111]",
            false,
            false,
            "",
            &json!({}),
        );
        assert_eq!(
            crate::drivers::initial_flags(&intel, true)["legacy_amdgpu"],
            false
        );
    }
    #[test]
    fn hybrid_pascal_has_a_working_nouveau_fallback() {
        let pci = "GPU [0300]: GTX 1050 [10de:1c81]\nGPU [0380]: Intel [8086:1111]";
        let plan = drivers(pci, true, false, "", &json!({"multilib":true}));
        assert_eq!(plan["nvidia"], "legacy");
        let list = crate::strings(&plan["packages"]).unwrap();
        assert!(!list.contains(&"nvidia-prime"));
        assert!(list.contains(&"vulkan-nouveau"));
        assert!(list.contains(&"lib32-vulkan-nouveau"));
        assert!(!describe(pci, true, false).to_string().contains("prime-run"));
    }
    #[test]
    fn unsupported_nvidia_and_vm() {
        let legacy = drivers(
            "GPU [0300]: GTX [10de:1b80]",
            false,
            false,
            "",
            &json!({"kernel":"linux-zen","multilib":true}),
        );
        assert!(legacy["repo_packages"]
            .as_array()
            .unwrap()
            .contains(&json!("linux-zen-headers")));
        let mixed = drivers(
            "GPU [0300]: GTX [10de:1b80]\nGPU [0300]: RTX [10de:2503]",
            true,
            false,
            "",
            &json!({"multilib":true}),
        );
        assert_eq!(mixed["nvidia"], "nouveau");
        assert!(mixed["repo_packages"].is_null());
        let vm = drivers("", false, false, "qemu", &json!({"multilib":true}));
        assert!(vm["packages"]
            .as_array()
            .unwrap()
            .contains(&json!("lib32-vulkan-swrast")));
        assert!(vm["packages"]
            .as_array()
            .unwrap()
            .contains(&json!("qemu-guest-agent")));
    }
}
