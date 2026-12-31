use anyhow::{bail, ensure, Context, Result};
use clap::Parser;
use furros_downloader::{usb, validate_hash, Http, Transfer, REPO};
use std::{
    env,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Parser, Debug)]
#[command(version, about = "FurrOS ISO downloader", name = "furros-downloader")]
struct Args {
    #[arg(long,default_value=REPO)]
    repo: String,
    /// Build tag (default: the latest release)
    #[arg(long)]
    tag: Option<String>,
    /// Where to put the ISO
    #[arg(long, default_value = ".")]
    dir: PathBuf,
    /// Write the ISO to a USB stick afterwards, with confirmation
    #[arg(long)]
    usb: bool,
    /// Don't delete the parts after joining
    #[arg(long)]
    keep_parts: bool,
    /// Expected ISO SHA-256 from an independently trusted source
    #[arg(long)]
    sha256: Option<String>,
    /// Download the Offline edition
    #[arg(long)]
    offline: bool,
}

#[derive(Clone, Copy)]
struct Language {
    ru: bool,
}

impl Language {
    fn current() -> Self {
        let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|k| env::var(k).ok())
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        Self {
            ru: lang.to_ascii_lowercase().starts_with("ru"),
        }
    }
    fn text<'a>(self, ru: &'a str, en: &'a str) -> &'a str {
        if self.ru {
            ru
        } else {
            en
        }
    }
    fn human(self, n: u64) -> String {
        let units = if self.ru {
            ["Б", "КБ", "МБ", "ГБ"]
        } else {
            ["B", "KB", "MB", "GB"]
        };
        if n < 1024 {
            return format!("{n} {}", units[0]);
        }
        let mut bytes = n as f64 / 1024.0;
        for (i, unit) in units.iter().enumerate().skip(1) {
            if bytes < 1024.0 || i == units.len() - 1 {
                return format!("{bytes:.1} {unit}");
            }
            bytes /= 1024.0;
        }
        unreachable!()
    }
    fn error(self, e: &anyhow::Error) -> String {
        let reason = format!("{e:#}");
        if !self.ru {
            return reason;
        }
        if let Some(req) = e.downcast_ref::<reqwest::Error>() {
            let msg = match req.status().map(|s| s.as_u16()) {
                Some(403 | 429) => "Достигнут лимит запросов или нет доступа",
                Some(404) => "Сборка не найдена. Проверь тег и доступ к репозиторию",
                Some(401) => "GitHub не принял токен",
                _ => "Ошибка сети",
            };
            return format!("{msg}. {reason}");
        }
        match reason.as_str() {
            "Expected ISO hash differs from the bundled checksum" => {
                "Указанная контрольная сумма не совпадает с суммой сборки.".into()
            }
            "Invalid expected ISO SHA-256" => {
                "Неверная контрольная сумма ISO. Нужны 64 шестнадцатеричные цифры.".into()
            }
            "Invalid GitHub repository" => {
                "Неверное имя репозитория GitHub. Нужен формат владелец/проект.".into()
            }
            "This release has no ISO for the selected edition" => {
                "В этом релизе нет образа выбранной редакции.".into()
            }
            "The ISO has no valid SHA-256 checksum" => {
                "Для этого ISO нет корректной контрольной суммы SHA-256.".into()
            }
            "The selected USB device changed" => "Выбранный носитель изменился.".into(),
            "The image does not fit the USB device" => {
                "Размер образа не подходит для носителя.".into()
            }
            "The image changed after verification" => "Образ изменился после проверки.".into(),
            "Writing to the USB device failed" => "Запись на флешку не удалась.".into(),
            "This ISO needs 512-byte logical sectors. Choose a different USB drive." => {
                "Для этого ISO нужна флешка с логическим сектором 512 байт. Выбери другой носитель."
                    .into()
            }
            "This download folder is already in use" => "Эта папка загрузки уже занята.".into(),
            _ => format!("Ошибка загрузчика. {reason}"),
        }
    }
}

struct Meter {
    stage: &'static str,
    previous: u64,
    at: Instant,
    lang: Language,
}

impl Meter {
    fn step(&mut self, stage: &'static str, done: u64, total: u64) {
        let now = Instant::now();
        if self.stage != stage || done < self.previous {
            if !self.stage.is_empty() {
                println!()
            }
            self.stage = stage;
            self.previous = done;
            self.at = now;
        } else if done != total && now.duration_since(self.at) < Duration::from_millis(100) {
            return;
        }
        let elapsed = now.duration_since(self.at).as_secs_f64();
        let delta = done - self.previous;
        let extra = if delta > 0 && elapsed >= 0.1 {
            format!("  {}/s", self.lang.human((delta as f64 / elapsed) as u64))
        } else {
            String::new()
        };
        let pct = (done as u128 * 100 / total.max(1) as u128).min(100) as usize;
        let fill = pct * 30 / 100;
        print!(
            "\r  {stage} [{}{}] {pct:3}%  {} / {}{extra}            ",
            "#".repeat(fill),
            ".".repeat(30 - fill),
            self.lang.human(done),
            self.lang.human(total)
        );
        let _ = io::stdout().flush();
        self.at = now;
        self.previous = done;
    }
}

fn prompt(input: &mut impl BufRead, question: &str) -> Result<String> {
    print!("{question}");
    io::stdout().flush()?;
    let mut reply = String::new();
    input.read_line(&mut reply)?;
    Ok(reply.trim().to_owned())
}

fn choose<'a>(
    input: &mut impl BufRead,
    disks: &'a [usb::Disk],
    size: u64,
    l: Language,
) -> Result<Option<&'a usb::Disk>> {
    if disks.is_empty() {
        bail!(
            "{}",
            l.text(
                "USB-флешка не найдена. Подключи её и запусти furros-downloader --usb ещё раз.",
                "No USB stick found. Plug it in and run furros-downloader --usb again."
            )
        )
    }
    println!("{}", l.text("\nНайденные USB-диски", "\nUSB disks found"));
    for (i, d) in disks.iter().enumerate() {
        println!("  {}) {}  {}  {}", i + 1, d.path, l.human(d.size), d.model)
    }
    let pick = prompt(
        input,
        l.text(
            "Номер флешки (Enter — отмена): ",
            "Stick number (Enter — cancel): ",
        ),
    )?;
    let Some(d) = pick
        .parse::<usize>()
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| disks.get(i))
    else {
        return Ok(None);
    };
    d.check(size)?;
    println!(
        "\n⚠ {} {} ({}, {}) {}",
        l.text("ВСЁ на", "EVERYTHING on"),
        d.path,
        d.model,
        l.human(d.size),
        l.text("будет удалено.", "will be erased.")
    );
    let typed = prompt(
        input,
        &format!(
            "{} {}: ",
            l.text("Чтобы продолжить, напиши", "To continue, type"),
            d.name()
        ),
    )?;
    Ok((typed == d.name()).then_some(d))
}

fn write_usb(iso: &Path, sha: &str, meter: &mut Meter, stop: &AtomicBool) -> Result<()> {
    let l = meter.lang;
    ensure!(
        cfg!(target_os = "linux"),
        "{}",
        l.text(
            "Для записи в Windows используй Rufus в режиме DD или Ventoy.",
            "Writing to a USB stick is Linux-only for now. Use Rufus (DD mode) or Ventoy"
        )
    );
    let disks = usb::disks()?;
    let Some(disk) = choose(&mut io::stdin().lock(), &disks, iso.metadata()?.len(), l)? else {
        println!(
            "{}",
            l.text("Отменено, ISO сохранён.", "Cancelled, the ISO is kept.")
        );
        return Ok(());
    };
    println!(
        "{}",
        l.text(
            "Записываю (нужен пароль sudo)…",
            "Writing (sudo password needed)…"
        )
    );
    usb::write(iso, disk, sha, stop, |s, n, t| meter.step(s, n, t))?;
    println!(
        "\n{}",
        l.text(
            "✓ Флешка готова! Загрузись с неё (меню загрузки: F8/F11/F12/Esc).",
            "✓ The stick is ready! Boot from it (boot menu: F8/F11/F12/Esc)."
        )
    );
    Ok(())
}

fn run(a: Args, l: Language, stop: &AtomicBool) -> Result<()> {
    println!("🐾 FurrOS Downloader");
    let expected = a
        .sha256
        .or_else(|| env::var("FURROS_ISO_SHA256").ok())
        .map(|s| validate_hash(&s))
        .transpose()?;
    let http = Http::new(env::var("GITHUB_TOKEN").ok())?;
    let b = http.find(&a.repo, a.tag.as_deref(), a.offline)?;
    ensure!(!stop.load(Ordering::Relaxed), "Stopped");
    let sha = http.expected_hash(&b, expected.as_deref())?;
    let mut meter = Meter {
        stage: "",
        previous: 0,
        at: Instant::now(),
        lang: l,
    };
    let iso = Transfer { http: &http, stop }.run(&b, &a.dir, &sha, a.keep_parts, |s, n, t| {
        meter.step(s, n, t)
    })?;
    println!(
        "\n{} {sha}",
        l.text("✓ ISO проверен: SHA-256", "✓ ISO checked: SHA-256")
    );
    println!(
        "{} {}",
        l.text("✓ Готово:", "✓ Done:"),
        std::path::absolute(&iso)?.display()
    );
    if a.usb {
        return write_usb(&iso, &sha, &mut meter, stop);
    }
    if cfg!(target_os = "linux") {
        println!(
            "{} furros-downloader --usb --dir {:?}{}{}",
            l.text("Записать на флешку:", "Write to a USB stick:"),
            a.dir,
            if a.offline { " --offline" } else { "" },
            a.tag.map(|s| format!(" --tag {s:?}")).unwrap_or_default()
        );
    } else {
        println!(
            "{}",
            l.text(
                "Записать на флешку можно через Rufus в режиме DD или Ventoy.",
                "Write to a USB stick with Rufus in DD mode or Ventoy."
            )
        );
    }
    Ok(())
}

fn main() {
    let a = Args::parse();
    let l = Language::current();
    let stop = Arc::new(AtomicBool::new(false));
    let interrupted = stop.clone();
    let result = ctrlc::set_handler(move || interrupted.store(true, Ordering::Relaxed))
        .context("Could not register the cancel handler")
        .and_then(|_| run(a, l, &stop));
    if let Err(e) = result {
        if stop.load(Ordering::Relaxed) {
            println!(
                "\n{}",
                l.text(
                    "Остановлено. Запусти ещё раз — скачивание продолжится с того же места.",
                    "Stopped. Run it again — the download resumes from the same point."
                )
            );
            std::process::exit(130);
        }
        println!("\n✗ {}", l.error(&e));
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_options_and_native_offline() {
        let a = Args::try_parse_from([
            "furros-downloader",
            "--dir",
            "Test Files",
            "--tag",
            "v1",
            "--repo",
            "x/y",
            "--usb",
            "--keep-parts",
            "--offline",
            "--sha256",
            "abc",
        ])
        .unwrap();
        assert_eq!(a.dir, Path::new("Test Files"));
        assert_eq!(a.repo, "x/y");
        assert_eq!(a.tag.as_deref(), Some("v1"));
        assert!(a.usb && a.keep_parts && a.offline);
        assert!(Args::try_parse_from(["x", "--dir"]).is_err());
    }
    #[test]
    fn units_match_legacy() {
        assert_eq!(Language { ru: true }.human(9), "9 Б");
        assert_eq!(Language { ru: false }.human(1536), "1.5 KB");
        assert_eq!(Language { ru: true }.human(1073741824), "1.0 ГБ");
    }
}
