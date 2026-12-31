#[path = "../../../installer/ui/src/messages.rs"]
mod messages;
#[path = "hardware/report.rs"]
mod report;
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::HashSet, env, fs, path::Path, process::Command};
#[derive(Clone, Debug)]
struct Card {
    vendor: String,
    device: String,
    name: String,
}
fn run_text(prog: &str, args: &[&str]) -> String {
    Command::new(prog)
        .args(args)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}
fn installed(pkg: &str, ubuntu: bool) -> bool {
    if ubuntu {
        let o = Command::new("dpkg-query")
            .args(["-W", "-f=${Status}", pkg])
            .output();
        o.is_ok_and(|r| {
            r.status.success()
                && String::from_utf8_lossy(&r.stdout).contains("install ok installed")
        })
    } else {
        Command::new("pacman")
            .args(["-Q", pkg])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}
fn pretty(v: &str, name: &str) -> String {
    let brand = match v {
        "10de" => "NVIDIA",
        "1002" => "AMD",
        "8086" => "Intel",
        _ => "",
    };
    let inner = Regex::new(r"\[([^\]]+)\]").unwrap();
    let short = Regex::new(r"^.*?(Corporation|Inc\.)\s*").unwrap();
    let model = inner
        .captures_iter(name)
        .last()
        .map(|c| c[1].to_owned())
        .filter(|s| s != "AMD/ATI")
        .unwrap_or_else(|| short.replace(name, "").into_owned());
    if !brand.is_empty() && !model.to_lowercase().contains(&brand.to_lowercase()) {
        format!("{brand} {model}").trim().into()
    } else {
        model
    }
}
fn devices(text: &str, class: &str) -> Vec<Card> {
    let r = Regex::new(&format!(
        r"\[{class}\]:\s*(.*?)\s*\[([0-9a-f]{{4}}):([0-9a-f]{{4}})\]"
    ))
    .unwrap();
    let rev = Regex::new(r"\s*\(rev [0-9a-f]+\)$").unwrap();
    text.lines()
        .filter_map(|line| r.captures(line))
        .map(|m| {
            let v = m[2].to_owned();
            let name = rev.replace(&m[1], "").trim().to_owned();
            Card {
                vendor: v,
                device: m[3].into(),
                name,
            }
        })
        .collect()
}
fn gpus(text: &str) -> Vec<Card> {
    devices(text, "03[0-9a-f]{2}")
        .into_iter()
        .map(|mut c| {
            c.name = pretty(&c.vendor, &c.name);
            c
        })
        .collect()
}
fn wifi(text: &str) -> Vec<String> {
    devices(text, "0280")
        .into_iter()
        .filter(|c| {
            c.vendor == "14e4"
                && matches!(
                    c.device.as_str(),
                    "4311"
                        | "4312"
                        | "4727"
                        | "4328"
                        | "432b"
                        | "4353"
                        | "4357"
                        | "4358"
                        | "4359"
                        | "4331"
                        | "43b1"
                        | "43a0"
                        | "4365"
                )
        })
        .map(|c| c.name)
        .collect()
}
fn family(d: &str) -> &'static str {
    match u16::from_str_radix(d, 16).unwrap_or(0) {
        0x1e00..=0xffff => "open",
        0x1340..=0x1dff => "legacy",
        _ => "nouveau",
    }
}
fn fingerprint(root: &Path) -> bool {
    fs::read_dir(root).into_iter().flatten().flatten().any(|e| {
        let v = fs::read_to_string(e.path().join("idVendor"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let p = fs::read_to_string(e.path().join("idProduct"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        !p.is_empty()
            && (matches!(
                v.as_str(),
                "06cb" | "27c6" | "138a" | "147e" | "10a5" | "1c7a" | "08ff" | "2808"
            ) || (v == "04f3" && p.starts_with("0c")))
    })
}
fn laptop() -> bool {
    fs::read_to_string("/sys/class/dmi/id/chassis_type")
        .map(|v| matches!(v.trim(), "8" | "9" | "10" | "14" | "31" | "32"))
        .unwrap_or_else(|_| {
            fs::read_dir("/sys/class/power_supply")
                .into_iter()
                .flatten()
                .flatten()
                .any(|d| d.file_name().to_string_lossy().starts_with("BAT"))
        })
}
fn apt_has(pkg: &str) -> bool {
    Command::new("apt-cache")
        .args(["policy", pkg])
        .env("LC_ALL", "C")
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|s| s.trim().strip_prefix("Candidate:"))
                    .any(|v| !v.trim().is_empty() && v.trim() != "(none)")
        })
}
fn pick(fam: &str, has: &impl Fn(&str) -> bool) -> Option<&'static str> {
    let candidates: &[&str] = if fam == "open" {
        &[
            "nvidia-driver-580-open",
            "nvidia-driver-570-open",
            "nvidia-driver-580",
            "nvidia-driver-570",
        ]
    } else {
        &[
            "nvidia-driver-580",
            "nvidia-driver-550",
            "nvidia-driver-535",
        ]
    };
    candidates.iter().find(|p| has(p)).copied()
}
const ARCH: &[&str] = &[
    "linux",
    "linux-zen",
    "linux-lts",
    "linux-cachyos",
    "linux-furros",
];
const UBUNTU: &[&str] = &["linux-generic", "linux-lowlatency"];
const NVIDIA_MODULES: &[&str] = &["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"];
#[derive(Default)]
struct Platform<'a> {
    multi: bool,
    laptop: bool,
    finger: bool,
    virt: &'a str,
    ubuntu: bool,
    kernels: &'a [&'a str],
}

fn plan(text: &str, platform: Platform<'_>, has: impl Fn(&str) -> bool) -> Value {
    let Platform {
        multi,
        laptop,
        finger,
        virt,
        ubuntu,
        kernels,
    } = platform;
    let mut pk: Vec<String> = Vec::new();
    let add = |p: &mut Vec<String>, items: &[&str]| p.extend(items.iter().map(|s| s.to_string()));
    let cs = gpus(text);
    let broad = wifi(text);
    let nv: Vec<_> = cs.iter().filter(|c| c.vendor == "10de").collect();
    let fams: HashSet<_> = nv.iter().map(|c| family(&c.device)).collect();
    let mut notes = Vec::new();
    let note =
        |n: &mut Vec<Value>, level: &str, t: &str, args: Vec<&str>| n.push(json!([level, t, args]));
    let mut r = json!({"nvidia":null,"early_kms":[],"drop_kms":false});
    let mut ks: Vec<_> = kernels
        .iter()
        .copied()
        .filter(|k| {
            if ubuntu {
                UBUNTU.contains(k)
            } else {
                ARCH.contains(k)
            }
        })
        .collect();
    if ks.is_empty() {
        ks.push(if ubuntu { "linux-generic" } else { "linux" });
    }
    if ubuntu {
        add(
            &mut pk,
            &[
                "libgl1-mesa-dri",
                "mesa-vulkan-drivers",
                "mesa-utils",
                "vulkan-tools",
            ],
        );
        if !nv.is_empty() {
            let f = if fams.contains("nouveau") {
                "nouveau"
            } else if fams.contains("legacy") {
                "legacy"
            } else {
                "open"
            };
            r["nvidia"] = json!(f);
            let names = nv
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if f == "nouveau" {
                pk.push("xserver-xorg-video-nouveau".into());
                note(&mut notes,"warn","{0}: старая карта NVIDIA (Kepler/Fermi) — используется свободный драйвер nouveau",vec![&names]);
            } else if let Some(driver) = pick(f, &has) {
                add(&mut pk, &[driver, "nvidia-settings"]);
                r["early_kms"] = json!(NVIDIA_MODULES);
                note(&mut notes, "ok", "{0}: {1}", vec![&names, driver]);
            } else {
                r["missing_driver"] = json!(true);
                note(
                    &mut notes,
                    "warn",
                    "{0}: нет доступного пакета NVIDIA. Проверь ubuntu-drivers devices.",
                    vec![&names],
                );
            }
        }
    } else {
        add(&mut pk, &["mesa", "vulkan-icd-loader", "mesa-utils"]);
        if multi {
            add(&mut pk, &["lib32-mesa", "lib32-vulkan-icd-loader"]);
        }
        if fams.len() > 1 {
            note(&mut notes,"warn","Для установленных карт NVIDIA нужны разные ветки драйвера. Для установки использую nouveau.",vec![]);
        }
    }
    for c in &cs {
        match c.vendor.as_str() {
            "10de" if ubuntu => (),
            "10de" => {
                let f = if fams.len() > 1 {
                    "nouveau"
                } else {
                    family(&c.device)
                };
                r["nvidia"] = json!(f);
                if f == "open" {
                    if ks == ["linux"] {
                        pk.push("nvidia-open".into())
                    } else {
                        pk.push("nvidia-open-dkms".into());
                        pk.extend(ks.iter().map(|k| format!("{k}-headers")));
                    }
                    add(&mut pk, &["nvidia-utils", "nvidia-settings"]);
                    if multi {
                        pk.push("lib32-nvidia-utils".into())
                    }
                    r["early_kms"] = json!(NVIDIA_MODULES);
                    r["drop_kms"] = json!(true);
                    note(
                        &mut notes,
                        "ok",
                        "{0}: драйвер NVIDIA (открытые модули)",
                        vec![&c.name],
                    );
                } else {
                    pk.push("vulkan-nouveau".into());
                    if multi {
                        pk.push("lib32-vulkan-nouveau".into());
                    }
                    if f == "legacy" {
                        let mut repo: Vec<_> = ks.iter().map(|k| format!("{k}-headers")).collect();
                        add(&mut repo, &["nvidia-580xx-dkms", "nvidia-580xx-utils"]);
                        if multi {
                            repo.push("lib32-nvidia-580xx-utils".into())
                        }
                        r["repo_packages"] = json!(repo);
                        r["repo_card"] = json!(c.name);
                        note(
                            &mut notes,
                            "warn",
                            "{0}: NVIDIA 580 требует проверки совместимости с Xorg. Запасной драйвер — Nouveau.",
                            vec![&c.name],
                        )
                    } else if fams.len() <= 1 {
                        note(
                            &mut notes,
                            "warn",
                            "{0}: свободный драйвер nouveau для старой NVIDIA.",
                            vec![&c.name],
                        );
                    }
                }
            }
            "1002" => {
                pk.push(
                    if ubuntu {
                        "mesa-va-drivers"
                    } else {
                        "vulkan-radeon"
                    }
                    .into(),
                );
                if multi && !ubuntu {
                    pk.push("lib32-vulkan-radeon".into())
                }
                note(
                    &mut notes,
                    "ok",
                    "{0}: драйвер AMD зависит от поколения карты.",
                    vec![&c.name],
                );
            }
            "8086" => {
                if ubuntu {
                    pk.push("intel-media-va-driver".into());
                    if has("i965-va-driver") {
                        pk.push("i965-va-driver".into())
                    }
                } else {
                    add(
                        &mut pk,
                        &["vulkan-intel", "intel-media-driver", "libva-intel-driver"],
                    );
                    if multi {
                        pk.push("lib32-vulkan-intel".into());
                    }
                }
                note(&mut notes, "ok", "{0}: драйвер Intel", vec![&c.name]);
            }
            _ => note(&mut notes, "ok", "{0}: стандартный драйвер", vec![&c.name]),
        }
    }
    if !ubuntu
        && r["nvidia"] != "open"
        && !pk.iter().any(|s| {
            matches!(
                s.as_str(),
                "vulkan-nouveau" | "vulkan-radeon" | "vulkan-intel"
            )
        })
    {
        pk.push("vulkan-swrast".into());
        if multi {
            pk.push("lib32-vulkan-swrast".into())
        }
    }
    if r["early_kms"]
        .as_array()
        .is_some_and(|modules| !modules.is_empty())
        && laptop
        && cs
            .iter()
            .any(|c| matches!(c.vendor.as_str(), "1002" | "8086"))
    {
        pk.push("nvidia-prime".into());
        note(
            &mut notes,
            "ok",
            if ubuntu {
                "Две видеокарты: игры можно запускать на NVIDIA через prime-select / offload"
            } else {
                "Две видеокарты: игры можно запускать на NVIDIA через prime-run"
            },
            vec![],
        );
    }
    if finger {
        pk.push("fprintd".into());
        note(
            &mut notes,
            "ok",
            "Сканер отпечатков пальцев: вход по пальцу (fprintd)",
            vec![],
        );
    }
    for name in &broad {
        if ubuntu {
            pk.push("bcmwl-kernel-source".into());
        }
        note(
            &mut notes,
            "ok",
            if ubuntu {
                "{0}: драйвер Wi-Fi Broadcom (bcmwl-kernel-source)"
            } else {
                "{0}: драйвер Wi-Fi Broadcom (DKMS)"
            },
            vec![name],
        );
    }
    match virt {
        "oracle" => {
            pk.push("virtualbox-guest-utils".into());
            if ubuntu {
                pk.push("virtualbox-guest-x11".into())
            }
        }
        "kvm" | "qemu" => add(&mut pk, &["qemu-guest-agent", "spice-vdagent"]),
        "vmware" => {
            pk.push("open-vm-tools".into());
            if ubuntu {
                pk.push("open-vm-tools-desktop".into())
            }
        }
        "microsoft" => {
            if ubuntu {
                if has("linux-cloud-tools-generic") {
                    pk.push("linux-cloud-tools-generic".into())
                }
            } else {
                pk.push("hyperv".into())
            }
        }
        _ => (),
    }
    if cs.is_empty() {
        note(
            &mut notes,
            "warn",
            "Видеокарту определить не удалось, поставлю универсальный драйвер",
            vec![],
        );
    }
    let mut seen = HashSet::new();
    pk.retain(|p| seen.insert(p.clone()));
    if ubuntu
        && (r["nvidia"] == "open"
            || r["nvidia"] == "legacy"
            || pk.contains(&"bcmwl-kernel-source".into()))
    {
        for k in ks {
            let h = k.replacen("linux-", "linux-headers-", 1);
            if !pk.contains(&h) {
                pk.insert(0, h)
            }
        }
    } else if !ubuntu && pk.contains(&"vulkan-radeon".into()) && ks.contains(&"linux-lts") {
        r["modprobe"] = json!({"20-furros-amdgpu.conf":"options amdgpu si_support=1 cik_support=1\noptions radeon si_support=0 cik_support=0\n"});
    }
    if !ubuntu {
        r["broadcom"] = json!(broad)
    }
    r["packages"] = json!(pk);
    r["notes"] = json!(notes);
    r
}
fn command(prog: &str, args: &[&str]) -> i32 {
    Command::new(prog)
        .args(args)
        .status()
        .map(|s| s.code().unwrap_or(1))
        .unwrap_or(1)
}
fn list_kernels(ubuntu: bool) -> Vec<&'static str> {
    let mut k: Vec<_> = (if ubuntu { UBUNTU } else { ARCH })
        .iter()
        .copied()
        .filter(|p| installed(p, ubuntu))
        .collect();
    if k.is_empty() {
        k.push(if ubuntu { "linux-generic" } else { "linux" });
    }
    k
}
fn modules() -> Vec<&'static str> {
    let mut out = Vec::new();
    if ["nvidia-open-dkms", "nvidia-dkms", "nvidia-580xx-dkms"]
        .iter()
        .any(|p| installed(p, false))
    {
        out.push("nvidia-dkms")
    } else if ["nvidia-open", "nvidia"]
        .iter()
        .any(|p| installed(p, false))
    {
        out.push("nvidia")
    }
    if installed("broadcom-wl-dkms", false) {
        out.push("wl")
    }
    out
}
fn verify(kernels: &[&str], kind: &str, repair: bool, sudo: bool) -> bool {
    let args = [&[kind][..], kernels].concat();
    if command("/usr/lib/furros/drivers/check-modules", &args) == 0 {
        return true;
    }
    if !repair || kind == "nvidia" {
        return false;
    }
    let mut paths: Vec<_> = fs::read_dir("/usr/lib/modules")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    for p in paths {
        if p.join("vmlinuz").is_file()
            && fs::read_to_string(p.join("pkgbase")).is_ok_and(|s| kernels.contains(&s.trim()))
        {
            if let Some(release) = p.file_name().and_then(|n| n.to_str()) {
                let args = ["/usr/bin/dkms", "autoinstall", "-k", release];
                if sudo {
                    command("sudo", &args);
                } else {
                    command(args[0], &args[1..]);
                }
            }
        }
    }
    command("/usr/lib/furros/drivers/check-modules", &args) == 0
}
const XORG_GUARD: &str = "/usr/lib/furros/update-center/xorg_guard";
fn hooks() -> std::result::Result<Vec<String>, i32> {
    let o = Command::new(XORG_GUARD)
        .arg("--hook-dirs")
        .output()
        .map_err(|_| 1)?;
    if !o.status.success() {
        return Err(o.status.code().unwrap_or(1));
    }
    Ok(String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(str::to_owned)
        .collect())
}
const SLEEP_FIX:&str="printf 'options nvidia NVreg_PreserveVideoMemoryAllocations=1\n' > /etc/modprobe.d/80-furros-nvidia-sleep.conf; systemctl enable nvidia-suspend.service nvidia-hibernate.service nvidia-resume.service 2>/dev/null; true";
fn as_admin(sudo: bool, args: &[&str]) -> i32 {
    if sudo {
        command("sudo", args)
    } else {
        command(args[0], &args[1..])
    }
}
fn rebuild_ubuntu(sudo: bool) -> i32 {
    let code = as_admin(sudo, &["update-initramfs", "-u", "-k", "all"]);
    if code != 0 {
        eprintln!("Ошибка сборки initramfs. Исправь её до перезагрузки. / Fix initramfs before rebooting.");
    } else {
        println!("✓ Готово. Перезагрузи компьютер / Done, please reboot");
    }
    code
}
fn legacy(text: &str, ubuntu: bool, multi: bool) -> i32 {
    let cards = gpus(text);
    let nv: HashSet<_> = cards
        .iter()
        .filter(|c| c.vendor == "10de")
        .map(|c| family(&c.device))
        .collect();
    if ubuntu {
        if nv.is_empty() {
            println!("Карта NVIDIA не обнаружена / No NVIDIA card detected.");
            return 1;
        }
        if nv.contains("nouveau") {
            println!("! Эта видеокарта NVIDIA слишком старая (Kepler/Fermi) для драйверов 535+/580+.\n  Оставляю свободный драйвер nouveau, чтобы экран не погас после перезагрузки.");
            return 1;
        }
        if !nv.contains("legacy") {
            eprintln!("Для этой карты проверь рекомендации ubuntu-drivers devices.");
            return 1;
        }
        let sudo = unsafe { libc::geteuid() } != 0;
        let result = as_admin(sudo, &["apt-get", "update", "--error-on=any"]);
        if result != 0 {
            return result;
        }
        let Some(drv) = pick("legacy", &apt_has) else {
            eprintln!("Нет подходящего пакета NVIDIA. Проверь ubuntu-drivers devices.");
            return 1;
        };
        let headers: Vec<_> = list_kernels(true)
            .iter()
            .map(|k| k.replacen("linux-", "linux-headers-", 1))
            .collect();
        let mut args = vec!["apt-get", "install", "-y"];
        args.extend(headers.iter().map(String::as_str));
        args.extend([drv, "nvidia-settings"]);
        let r = as_admin(sudo, &args);
        if r != 0 {
            return r;
        }
        as_admin(sudo, &["sh", "-c", SLEEP_FIX]);
        return rebuild_ubuntu(sudo);
    } else {
        if nv.is_empty() {
            eprintln!(
                "Карта NVIDIA не обнаружена. Проверь вывод lspci -nn. / No NVIDIA GPU detected."
            );
            return 2;
        }
        if nv.len() != 1 || !nv.contains("legacy") {
            eprintln!("Обнаруженная конфигурация NVIDIA требует другой ветки драйвера. NVIDIA 580xx не установлен.");
            return 2;
        }
        let mut pk: Vec<String> = list_kernels(false)
            .iter()
            .map(|k| format!("{k}-headers"))
            .collect();
        pk.extend(["nvidia-580xx-dkms".into(), "nvidia-580xx-utils".into()]);
        if multi {
            pk.push("lib32-nvidia-580xx-utils".into());
        }
        let in_repo = Command::new("pacman")
            .args(["-Si", "furros/nvidia-580xx-dkms"])
            .output()
            .is_ok_and(|r| r.status.success());
        let r = if in_repo {
            let hooks = match hooks() {
                Ok(h) => h,
                Err(r) => return r,
            };
            println!("Ставлю nvidia-580xx из репозитория FurrOS (вместе с обновлением системы).\nЕсли спросят про конфликт с nvidia-utils / lib32-nvidia-utils — отвечай y: они заменятся на nvidia-580xx.");
            let mut args = vec!["pacman", "-Syu"];
            args.extend(hooks.iter().map(String::as_str));
            args.push("--needed");
            args.extend(pk.iter().map(String::as_str));
            command("sudo", &args)
        } else {
            if command(XORG_GUARD, &["--aur"]) != 0 {
                return 1;
            }
            let helper = ["yay", "paru"].iter().find(|p| {
                Command::new("which")
                    .arg(p)
                    .output()
                    .is_ok_and(|o| o.status.success())
            });
            let Some(helper) = helper else {
                println!("Нужен помощник AUR (yay). Поставь набор «AUR» или: https://aur.archlinux.org/packages/yay-bin");
                return 1;
            };
            println!("Ставлю nvidia-580xx-dkms из AUR. Это займёт несколько минут.\nЕсли спросят про конфликт с nvidia-utils / lib32-nvidia-utils — отвечай y: они заменятся на nvidia-580xx.");
            let mut args = vec!["-Syu", "--needed"];
            args.extend(pk.iter().map(String::as_str));
            args.push("nvidia-580xx-settings");
            command(helper, &args)
        };
        if r != 0 {
            return r;
        }
        if !verify(&list_kernels(false), "nvidia-dkms", true, true) {
            eprintln!("Incomplete NVIDIA 580xx modules. Check dkms status before rebooting.");
            return 1;
        }
        let conf = "/etc/mkinitcpio.conf.d/furros.conf";
        let cmd=format!("printf 'MODULES=(nvidia nvidia_modeset nvidia_uvm nvidia_drm)\\n' > /etc/mkinitcpio.conf.d/furros-nvidia.conf && {{ [ ! -f {conf} ] || sed -i 's/\\bkms //' {conf}; }} && {{ {SLEEP_FIX}; }} && mkinitcpio -P");
        let r = command("sudo", &["sh", "-c", &cmd]);
        if r != 0 {
            return r;
        }
    }
    println!("✓ Готово. Перезагрузи компьютер / Done, please reboot");
    0
}
fn main_inner() -> std::result::Result<i32, Box<dyn std::error::Error>> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let ubuntu = args.iter().any(|a| a == "--ubuntu");
    args.retain(|a| a != "--ubuntu");
    let diagnostic = args.is_empty();
    let text = if diagnostic {
        report::pci()
    } else {
        run_text("lspci", &["-nn"])
    };
    if args == ["--gpu-names"] {
        println!(
            "{}",
            gpus(&text)
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Ok(0);
    }
    let db = if diagnostic {
        report::inventory(ubuntu)
    } else {
        None
    };
    let ks = if diagnostic {
        report::kernels(db.as_ref(), ubuntu)
    } else {
        list_kernels(ubuntu)
    };
    let install = args.iter().any(|a| a == "--install");
    let old =
        args == ["--nvidia-legacy"] || (ubuntu && args.iter().any(|a| a == "--nvidia-legacy"));
    if !ubuntu
        && (install || old)
        && fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|s| s == "systemd.volatile=overlay")
    {
        eprintln!("Временный снимок. Выбери обычный пункт FurrOS в меню загрузки перед установкой драйверов.");
        return Ok(1);
    }
    if install && unsafe { libc::geteuid() } != 0 {
        eprintln!("Запусти через sudo: sudo furros-drivers --install");
        return Ok(1);
    }
    if !ubuntu && args == ["--verify"] {
        let checks = modules();
        if checks.is_empty() {
            println!("No managed external kernel modules are installed.");
        }
        return Ok(
            if checks
                .iter()
                .map(|k| verify(&ks, k, false, false))
                .collect::<Vec<_>>()
                .iter()
                .all(|v| *v)
            {
                0
            } else {
                1
            },
        );
    }
    let multi = if ubuntu {
        run_text("dpkg", &["--print-foreign-architectures"])
            .split_whitespace()
            .any(|s| s == "i386")
    } else {
        run_text("pacman-conf", &["--repo-list"])
            .lines()
            .any(|s| s == "multilib")
    };
    if old {
        return Ok(legacy(&text, ubuntu, multi));
    }
    if !ubuntu
        && !(args.is_empty()
            || args == ["--json"]
            || args == ["--install"]
            || args == ["--install", "--noconfirm"]
            || args == ["--noconfirm", "--install"])
    {
        eprintln!("furros-drivers [--verify | --install [--noconfirm] | --nvidia-legacy | --display-report [--previous] | --repair-x11 [--check]]");
        return Ok(2);
    }
    if ubuntu && install {
        let code = Command::new("apt-get")
            .args(["update", "--error-on=any"])
            .env("DEBIAN_FRONTEND", "noninteractive")
            .status()?
            .code()
            .unwrap_or(1);
        if code != 0 {
            return Ok(code);
        }
    }
    let result = plan(
        &text,
        Platform {
            multi,
            laptop: laptop(),
            finger: fingerprint(Path::new("/sys/bus/usb/devices")),
            virt: run_text("systemd-detect-virt", &["--vm"]).trim(),
            ubuntu,
            kernels: &ks,
        },
        apt_has,
    );
    if args == ["--json"] {
        println!("{result}");
        return Ok(0);
    }
    let mut pk: Vec<_> = result["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if !ubuntu && result["broadcom"].as_array().is_some_and(|a| !a.is_empty()) {
        pk.push("broadcom-wl-dkms".into());
        for k in &ks {
            let h = format!("{k}-headers");
            if !pk.contains(&h) {
                pk.push(h)
            }
        }
    }
    if !install {
        return Ok(report::show(&text, db.as_ref(), &result, &pk, ubuntu));
    }
    println!(
        "🐾 FurrOS{}: видеокарты / graphics cards\n",
        if ubuntu { " (Ubuntu LTS)" } else { "" }
    );
    for n in result["notes"].as_array().unwrap() {
        let msg = n[1]
            .as_str()
            .unwrap()
            .replace("{0}", n[2][0].as_str().unwrap_or(""))
            .replace("{1}", n[2][1].as_str().unwrap_or(""));
        println!("  {} {msg}", if n[0] == "ok" { "✓" } else { "!" });
    }
    let missing: Vec<_> = pk
        .iter()
        .filter(|p| !installed(p, ubuntu))
        .map(String::as_str)
        .collect();
    println!("\nНужные пакеты / packages: {}", pk.join(" "));
    if result["missing_driver"] == true {
        return Ok(1);
    }
    if missing.is_empty() {
        println!("✓ Всё уже установлено / everything is installed")
    } else {
        println!("Не хватает / missing: {}", missing.join(" "))
    }
    if !missing.is_empty() {
        let code = if ubuntu {
            Command::new("apt-get")
                .args(["install", "-y"])
                .args(&missing)
                .env("DEBIAN_FRONTEND", "noninteractive")
                .status()?
                .code()
                .unwrap_or(1)
        } else {
            let opts = if installed("nvidia-580xx-utils", false) {
                match hooks() {
                    Ok(h) => h,
                    Err(r) => return Ok(r),
                }
            } else {
                Vec::new()
            };
            let mut args2 = vec!["-Syu"];
            args2.extend(opts.iter().map(String::as_str));
            args2.push("--needed");
            if args.iter().any(|s| s == "--noconfirm") {
                args2.push("--noconfirm")
            }
            args2.extend(missing);
            command("pacman", &args2)
        };
        if code != 0 {
            return Ok(code);
        }
    }
    if !ubuntu {
        for k in modules() {
            if !verify(&list_kernels(false), k, true, false) {
                eprintln!(
                    "Incomplete driver installation. Check the kernel headers and dkms status."
                );
                return Ok(1);
            }
        }
    }
    let early = result["early_kms"]
        .as_array()
        .is_some_and(|v| !v.is_empty());
    let mut rebuild = early;
    if let Some(m) = result["modprobe"].as_object() {
        for (n, t) in m {
            let p = Path::new("/etc/modprobe.d").join(n);
            let text = t.as_str().unwrap();
            if fs::read_to_string(&p).ok().as_deref() != Some(text) {
                fs::write(p, text)?;
                rebuild = true;
            }
        }
    }
    if early {
        if !ubuntu {
            fs::create_dir_all("/etc/mkinitcpio.conf.d")?;
            fs::write(
                "/etc/mkinitcpio.conf.d/furros-nvidia.conf",
                format!("MODULES=({})\n", NVIDIA_MODULES.join(" ")),
            )?;
            let conf = Path::new("/etc/mkinitcpio.conf.d/furros.conf");
            if conf.exists() {
                fs::write(
                    conf,
                    Regex::new(r"\bkms ")
                        .unwrap()
                        .replace_all(&fs::read_to_string(conf)?, "")
                        .as_bytes(),
                )?;
            }
        }
        command("sh", &["-c", SLEEP_FIX]);
    }
    if ubuntu {
        return Ok(rebuild_ubuntu(false));
    } else if rebuild {
        let c = command("mkinitcpio", &["-P"]);
        if c != 0 {
            return Ok(c);
        }
    }
    println!("✓ Готово. Перезагрузи компьютер / Done, please reboot");
    Ok(0)
}
fn main() {
    furros_system_tools::show_version!();
    match main_inner() {
        Ok(n) => std::process::exit(n),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hybrid() {
        let s="VGA [0300]: NVIDIA Corporation GA106 [GeForce RTX 3060] [10de:2503]\nVGA [0300]: Intel [8086:1111]\nWiFi [0280]: Broadcom [14e4:4365]";
        let p = plan(
            s,
            Platform {
                multi: true,
                laptop: true,
                finger: true,
                virt: "kvm",
                ubuntu: false,
                kernels: &["linux-lts"],
            },
            |_| false,
        );
        assert_eq!(gpus(s)[0].name, "NVIDIA GeForce RTX 3060");
        assert_eq!(p["nvidia"], "open");
        assert!(p["packages"]
            .as_array()
            .unwrap()
            .contains(&json!("nvidia-prime")));
        assert_eq!(p["broadcom"][0], "Broadcom");
    }
    #[test]
    #[ignore = "run with tests/compare_hardware.py and a disposable reference file"]
    fn reference_plans() {
        let cases = std::fs::read_to_string(env::var_os("FURROS_PLAN_REFERENCE").unwrap()).unwrap();
        let mut count = 0;
        for row in cases.lines() {
            let item: Value = serde_json::from_str(row).unwrap();
            let kernels: Vec<_> = item["kernels"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                .collect();
            let result = plan(
                item["pci"].as_str().unwrap(),
                Platform {
                    multi: item["multi"] == true,
                    laptop: item["laptop"] == true,
                    finger: item["finger"] == true,
                    virt: item["virt"].as_str().unwrap(),
                    ubuntu: item["ubuntu"] == true,
                    kernels: &kernels,
                },
                |name| item["available"].as_array().unwrap().contains(&json!(name)),
            );
            assert_eq!(item["expected"], result, "plan {}", item["case"]);
            for message in result["notes"].as_array().unwrap() {
                assert!(
                    report::has_translation(message[1].as_str().unwrap()),
                    "{message}"
                );
            }
            count += 1;
        }
        assert!(count > 0);
        println!("Matched {count} hardware configurations");
    }
    #[test]
    fn mixed() {
        let p = plan(
            "VGA [0300]: A [10de:2503]\nVGA [0300]: B [10de:1340]",
            Platform::default(),
            |_| false,
        );
        assert_eq!(p["nvidia"], "nouveau");
        assert_eq!(p["notes"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn unavailable_ubuntu_driver_cannot_enable_kms_or_prime() {
        let p = plan(
            "VGA [0300]: NV [10de:1c81]\nVGA [0300]: Intel [8086:1111]",
            Platform {
                laptop: true,
                ubuntu: true,
                ..Platform::default()
            },
            |_| false,
        );
        assert_eq!(p["missing_driver"], true);
        assert_eq!(p["early_kms"], json!([]));
        assert!(!p["packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pkg| pkg.as_str().unwrap().starts_with("nvidia")));
    }

    #[test]
    fn legacy_without_nvidia_is_a_no_op() {
        assert_eq!(legacy("VGA [0300]: Intel [8086:1111]", false, false), 2);
        assert_eq!(legacy("VGA [0300]: NV [10de:2503]", true, true), 1);
    }

    #[test]
    fn supported_headers_and_fallback_for_pascal() {
        let p = plan(
            "VGA [0300]: GP107 [10de:1c81]",
            Platform {
                multi: true,
                kernels: ARCH,
                ..Platform::default()
            },
            |_| false,
        );
        assert_eq!(p["nvidia"], "legacy");
        assert_eq!(p["notes"][0][0], "warn");
        assert_eq!(p["early_kms"], json!([]));
        for kernel in ARCH {
            assert!(p["repo_packages"]
                .as_array()
                .unwrap()
                .contains(&json!(format!("{kernel}-headers"))));
        }
        assert!(p["packages"]
            .as_array()
            .unwrap()
            .contains(&json!("lib32-vulkan-nouveau")));
    }

    #[test]
    fn ubuntu() {
        let p = plan(
            "VGA [0300]: A [10de:1340]",
            Platform {
                ubuntu: true,
                ..Platform::default()
            },
            |p| p == "nvidia-driver-535",
        );
        assert_eq!(p["nvidia"], "legacy");
        assert!(p["packages"]
            .as_array()
            .unwrap()
            .contains(&json!("nvidia-driver-535")));
        assert_eq!(p["packages"][0], "linux-headers-generic");
    }
}
