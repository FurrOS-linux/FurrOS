use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

const BACKEND: &str = "/usr/lib/furros/installer/furros-installer-backend";
#[derive(Default)]
pub struct Inventory {
    pub disks: Vec<Value>,
    pub zones: Vec<String>,
    pub network: bool,
    pub gpu: Value,
    pub ram: u64,
    pub battery: bool,
    pub secure: bool,
    pub ia32: bool,
    pub firmware_error: bool,
    pub ia32_runtime_error: bool,
    pub no_efi_vars: bool,
    pub error: String,
    pub analysis_failed: bool,
    pub read_only: bool,
    pub live_media: bool,
    pub recovery: String,
    pub last_completed: Option<installation_step::Step>,
}
impl Inventory {
    pub fn boot_allowed(&self, shared: bool) -> bool {
        !(self.secure
            || self.firmware_error
            || self.ia32_runtime_error
            || (shared && self.no_efi_vars))
    }
    // The exported status is a fixed code. Never copy device names or raw scan errors.
    pub fn disk_status(&self) -> (&'static str, &'static str) {
        if self.error.ends_with("Live medium unavailable") {
            ("missing-source", "Не удалось определить установочный носитель. Оставь его подключённым и нажми «Проверить снова». Форматировать диск не нужно.")
        } else if !self.error.is_empty() {
            ("scan-error", "Не удалось получить список дисков. Нажми «Проверить снова».")
        } else if self.suitable().next().is_some() {
            ("ready", "")
        } else if !self.disks.is_empty() {
            ("too-small", "Доступные для записи диски меньше 20 ГиБ. Это размер всего диска.")
        } else if self.read_only {
            ("read-only", "Диски найдены, но доступны только для чтения. Проверь подключение диска.")
        } else if self.live_media {
            ("live-only", "Вижу только установочный носитель. Проверь, виден ли внутренний диск в UEFI.")
        } else {
            ("none", "Linux не видит дисков. Проверь, виден ли внутренний диск в UEFI.")
        }
    }
    pub fn disk_problem(&self) -> &'static str {
        self.disk_status().1
    }
    pub fn suitable(&self) -> impl Iterator<Item = &Value> {
        self.disks.iter().filter(|d| large_enough(d))
    }
}
fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}
fn list(path: &str) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .collect()
}
pub fn recheck(ctx: egui::Context) -> Receiver<bool> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let ok = Command::new("timeout")
            .args(["-k", "3", "15", BACKEND, "--check-mirrors"])
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        let _ = tx.send(ok);
        ctx.request_repaint();
    });
    rx
}
pub fn scan(ctx: egui::Context, dry: bool) -> Receiver<Inventory> {
    scan_disk(ctx, dry, None)
}

pub fn scan_disk(
    ctx: egui::Context,
    dry: bool,
    analyze_disk: Option<String>,
) -> Receiver<Inventory> {
    let (send, recv) = channel();
    std::thread::spawn(move || {
        let mut v = Inventory::default();
        for row in read("/usr/share/zoneinfo/zone.tab")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            if let Some(zone) = row.split('\t').nth(2) {
                v.zones.push(zone.to_owned());
            }
        }
        let fallback = v.zones.is_empty();
        if fallback {
            v.zones.extend(
                [
                    "Europe/Moscow",
                    "Europe/Kaliningrad",
                    "Europe/Samara",
                    "Asia/Yekaterinburg",
                    "Asia/Omsk",
                    "Asia/Novosibirsk",
                    "Asia/Krasnoyarsk",
                    "Asia/Irkutsk",
                    "Asia/Yakutsk",
                    "Asia/Vladivostok",
                    "Asia/Magadan",
                    "Asia/Kamchatka",
                    "Europe/Kyiv",
                    "Europe/Minsk",
                    "Asia/Almaty",
                    "Europe/Berlin",
                    "Europe/London",
                    "America/New_York",
                ]
                .map(String::from),
            );
        }
        v.zones.push("UTC".into());
        v.zones.extend(
            cat()["languages"]
                .as_object()
                .unwrap()
                .values()
                .map(|l| s(&l[3]).to_owned()),
        );
        if !fallback {
            v.zones.sort();
        }
        let mut known = std::collections::HashSet::new();
        v.zones.retain(|z| known.insert(z.clone()));
        if dry {
            v.disks = demo();
            v.ram = 8192;
            v.network = true;
            v.gpu = json!([[
                "ok",
                "{0}: драйвер NVIDIA (открытые модули)",
                ["NVIDIA GeForce RTX 3060"]
            ]]);
        } else {
            v.ram = crate::ram::total_mib(&read("/proc/meminfo")).unwrap_or_default();
            let probe = |mode: &str| {
                let attempt = || {
                    Command::new("timeout")
                        .args(["-k", "3", "15", BACKEND, mode])
                        .output()
                        .ok()
                };
                let mut result = attempt()?;
                // Cold reads from compressed Live media can time out during startup.
                if mode == "--gpu-notes" && result.status.code() == Some(124) {
                    result = attempt()?;
                }
                result.status.success().then_some(result)
            };
            let mirrors = std::thread::spawn(move || probe("--check-mirrors").is_some());
            v.gpu = probe("--gpu-notes")
                .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                .unwrap_or_default();
            v.battery = list("/sys/class/power_supply").iter().any(|dir| {
                std::fs::read_to_string(dir.join("status")).is_ok_and(|s| s.trim() == "Discharging")
            });
            match firmware::for_install() {
                Ok(fw) => {
                    v.ia32 = fw == firmware::Firmware::Ia32;
                    v.no_efi_vars = fw != firmware::Firmware::Bios && fw.require_shared().is_err();
                }
                Err(firmware::IA32_VARIABLE_ERROR) => {
                    v.ia32 = true;
                    v.ia32_runtime_error = true;
                }
                Err(_) => v.firmware_error = true,
            }
            v.secure = !v.ia32_runtime_error
                && list("/sys/firmware/efi/efivars").iter().any(|p| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .starts_with("SecureBoot-")
                        && std::fs::read(p).is_ok_and(|b| b.get(4) == Some(&1))
                });
            let probe_disks = |disk: Option<&str>| -> Result<Value, String> {
                let (deadline, request) = match disk {
                    Some(path) => ("300", json!({"diagnostics":true, "analyze_disk":path})),
                    None => ("45", json!({"diagnostics":true, "quick":true})),
                };
                // Only the read-only probe has a deadline. An active install
                // must never be killed while writing a partition or filesystem.
                let mut child = Command::new("/usr/bin/timeout")
                    .args([
                        "-k",
                        "5",
                        deadline,
                        "/usr/bin/sudo",
                        "-n",
                        BACKEND,
                        "--scan",
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| e.to_string())?;
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(request.to_string().as_bytes())
                    .map_err(|e| e.to_string())?;
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                if !out.status.success() {
                    let reason: String = String::from_utf8_lossy(&out.stderr)
                        .trim()
                        .chars()
                        .take(500)
                        .collect();
                    return Err(format!("{} · {reason}", out.status));
                }
                serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
            };
            let scan = probe_disks(analyze_disk.as_deref()).or_else(|e| {
                if analyze_disk.is_none() {
                    return Err(e);
                }
                eprintln!("NTFS analysis failed: {e}");
                v.analysis_failed = true;
                probe_disks(None)
            });
            v.network = mirrors.join().unwrap_or(false);
            match scan {
                Ok(mut data) => {
                    v.read_only = data["read_only"] == true;
                    v.live_media = data["live_media"] == true;
                    v.recovery = s(&data["recovery"]).to_owned();
                    v.last_completed = installation_step::Step::parse(s(&data["last_completed"]));
                    match data["disks"].take() {
                        Value::Array(ds) if !ds.is_empty() || data["unavailable"] != true => {
                            v.disks = ds
                        }
                        _ => v.error = "Disk inventory unavailable".into(),
                    }
                }
                Err(e) => v.error = e,
            }
        }
        let _ = send.send(v);
        ctx.request_repaint();
    });
    recv
}

pub enum Event {
    Line(String),
    Done(Result<(), String>),
}
pub struct Job {
    pub events: Receiver<Event>,
    pub reply: Sender<bool>,
}

/// This path never passes a plan or credentials to the installer.
pub fn finish_recovery(ctx: egui::Context) -> Job {
    let (tx, events) = channel();
    let (reply, _) = channel();
    std::thread::spawn(move || {
        let result = Command::new("/usr/bin/sudo")
            .args(["-n", BACKEND, "--finish-recovery"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())
            .and_then(|output| {
                if output.status.success() {
                    let _ = tx.send(Event::Line("@@P 100.0 OK".into()));
                    Ok(())
                } else {
                    Err(format!(
                        "{} {}",
                        output.status,
                        String::from_utf8_lossy(&output.stderr)
                    ))
                }
            });
        let _ = tx.send(Event::Done(result));
        ctx.request_repaint();
    });
    Job { events, reply }
}

fn positive_reply(payload: &str) -> &'static str {
    let Ok(question) = serde_json::from_str::<Value>(payload) else {
        return "abort";
    };
    match question.get("action") {
        None => "skip",
        Some(v) if v == "continue" => "continue",
        Some(v) if v == "retry" => "retry",
        _ => "abort",
    }
}

#[test]
fn prompts_cannot_skip_required_packages() {
    assert_eq!(positive_reply(r#"{"action":"continue"}"#), "continue");
    assert_eq!(positive_reply(r#"{"action":"retry"}"#), "retry");
    assert_eq!(positive_reply(r#"{"action":"unknown"}"#), "abort");
    assert_eq!(positive_reply("broken"), "abort");
    assert_eq!(positive_reply(r#"{"title":"extra"}"#), "skip");
}

pub fn install(ctx: egui::Context, plan: Value, dry: bool) -> Job {
    let (tx, events) = channel();
    let (reply, rx) = channel();
    std::thread::spawn(move || {
        let run = || -> Result<(), String> {
            if dry && !Path::new(BACKEND).is_file() {
                for (i, step) in rows(&cat()["steps"]).iter().enumerate() {
                    let _ = tx.send(Event::Line(format!("@@S {}", s(&step[0]))));
                    let _ = tx.send(Event::Line(format!("@@P {} Demo", i * 10)));
                    ctx.request_repaint();
                    std::thread::sleep(std::time::Duration::from_millis(1100));
                }
                return Ok(());
            }
            let mut cmd = if dry {
                let mut c = Command::new(BACKEND);
                c.args(["--interactive", "--dry-run"]);
                c
            } else {
                let mut c = Command::new("/usr/bin/sudo");
                c.args(["-n", BACKEND, "--interactive"]);
                c
            };
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            let mut input = child.stdin.take().unwrap();
            let lines = BufReader::new(child.stdout.take().unwrap());
            let sent = writeln!(input, "{plan}").is_ok();
            drop(plan);
            for raw in lines.split(b'\n') {
                let Ok(bytes) = raw else { break };
                let line = String::from_utf8_lossy(&bytes).into_owned();
                let question = line.strip_prefix("@@C ").map(positive_reply);
                let _ = tx.send(Event::Line(line));
                ctx.request_repaint();
                if let Some(action) = question {
                    let answer = if rx.recv().unwrap_or(false) {
                        action
                    } else {
                        "abort"
                    };
                    let _ = writeln!(input, "{answer}");
                }
            }
            drop(input);
            match child.wait() {
                Ok(status) if status.success() && sent => Ok(()),
                Ok(status) => Err(status.to_string()),
                Err(e) => Err(e.to_string()),
            }
        };
        let result = run();
        let _ = tx.send(Event::Done(result));
        ctx.request_repaint();
    });
    Job { events, reply }
}

#[cfg(test)]
mod inventory_tests {
    use super::*;
    #[test]
    fn distinguishes_filtered_disks_from_scan_failure() {
        let mut v = Inventory::default();
        assert!(v.disk_problem().starts_with("Linux"));
        v.live_media = true;
        assert!(v.disk_problem().contains("установочный носитель"));
        v.read_only = true;
        assert!(v.disk_problem().contains("только для чтения"));
        v.disks.push(json!({"size":19 * GIB}));
        assert!(v.suitable().next().is_none());
        assert!(v.disk_problem().contains("20 ГиБ"));
        v.error = "exit status: 1 · Live medium unavailable".into();
        assert!(v.disk_problem().contains("установочный носитель"));
        assert!(!v.disk_problem().contains("Linux не видит"));
        v.error = "lsblk failed".into();
        assert!(v.disk_problem().starts_with("Не удалось"));
        v.disks.push(json!({"size":20 * GIB}));
        assert_eq!(v.suitable().count(), 1);
    }
}
