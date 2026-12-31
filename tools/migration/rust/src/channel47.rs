//! Arch package transition to the published 4.7 channel.
//! The caller supplies no package paths, channel, device or update command.
use super::{
    check_boot_guard, check_not_snapshot, local_packages, release, repository,
    source_file::{atomic, backup_before_47, existing},
    stage_47, urls_47, Packages, Stage, BASE_PACKAGES, SIGNER, SPLIT_PACKAGES, TARGET_47,
};
use furros_update_tools::{
    channel_sources::{activate, managed_arch, source_data, Sources, ARCH_LIST},
    checked, err, executable, root, Result,
};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};
mod legacy;

const ARCH_KEY: &str = "/usr/share/pacman/keyrings/furros.gpg";
const TRUST: &str = "/usr/share/pacman/keyrings/furros-trusted";
const BRAND: &str = "/usr/share/furros/build-version";
const UPDATER: &str = "/usr/local/bin/furros-update";
const PACMAN: &str = "/usr/bin/pacman";
const RELEASE: &str = "/etc/os-release";
const STATE: &str = "/var/lib/furros-migration";
const PENDING: &str = "arch-47-running";
const GUARD: &str = "arch-47-reboot";
const OLD_VERSIONS: [&str; 3] = ["1.0-beta.4.2", "1.0-beta.4.3", "1.0-beta.4.3.2"];
const OWNERS: [(&str, &str); 4] = [
    (UPDATER, "furros-update"),
    (BRAND, "furros-core"),
    (
        "/usr/local/bin/furros-control-center",
        "furros-control-center",
    ),
    ("/usr/local/bin/furros-report", "furros-report"),
];
fn ensure(ok: bool, msg: impl Into<String>) -> Result<()> {
    if !ok {
        return Err(err(msg));
    }
    Ok(())
}
fn normal(p: &str) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}
fn ordinary_text(p: &str) -> Result<String> {
    ensure(normal(p), format!("Проверьте файл {p}."))?;
    Ok(fs::read_to_string(p)?.trim().to_owned())
}
fn state(name: &str) -> PathBuf {
    Path::new(STATE).join(name)
}
fn marker(name: &str) -> Result<Option<String>> {
    Ok(existing(&state(name))?
        .map(String::from_utf8)
        .transpose()?
        .map(|s| s.trim().to_owned()))
}
fn directory(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure(
                m.is_dir() && m.uid() == 0 && m.mode() & 0o022 == 0,
                format!("Проверьте каталог {}.", p.display()),
            )?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn state_dir() -> Result<()> {
    let dir = Path::new(STATE);
    if !directory(dir)? {
        fs::DirBuilder::new().mode(0o700).create(dir)?;
        File::open(dir.parent().unwrap())?.sync_all()?;
    }
    Ok(())
}
fn packages() -> Result<String> {
    checked(&[PACMAN, "-Q"], 60)
}
fn owner(path: &str, name: &str) -> Result<()> {
    ensure(
        normal(path) && checked(&[PACMAN, "-Qqo", path], 20)? == name,
        format!("Проверьте файл {path} и пакет {name}."),
    )
}
fn verify_install(here: &Path, version: &str, pkgs: &Packages) -> Result<()> {
    ensure(
        ordinary_text(BRAND)? == version,
        "Версия в build-version не совпадает с os-release.",
    )?;
    ensure(
        normal(ARCH_KEY) && ordinary_text(TRUST)?.to_ascii_uppercase() == format!("{SIGNER}:4:"),
        "Проверьте установленный ключ репозитория FurrOS.",
    )?;
    ensure(
        normal(UPDATER) && executable(UPDATER),
        "Нет штатного furros-update.",
    )?;
    if version != TARGET_47 {
        ensure(
            BASE_PACKAGES.iter().all(|n| pkgs.contains_key(*n))
                && owner(UPDATER, "furros-branding").is_ok(),
            "Не удалось подтвердить пакеты исходной версии.",
        )?;
        return Ok(());
    }
    let full = pkgs.contains_key("furros-branding");
    for (p, n) in OWNERS {
        if !full && matches!(n, "furros-control-center" | "furros-report") {
            continue;
        }
        ensure(
            pkgs.contains_key(n),
            format!("Проверьте файл {p} и пакет {n}."),
        )?;
        owner(p, n)?;
    }
    if full {
        ensure(
            SPLIT_PACKAGES
                .iter()
                .all(|n| *n == "furros-desktop" || pkgs.contains_key(*n)),
            "Переход не завершён. Проверьте пакеты FurrOS и журнал pacman.",
        )?;
    }
    ensure(Command::new(here.join("update_keys")).status()?.success(),
        "Не удалось подтвердить ключи pacman. Выполните furros-update --verify-keys и проверьте журнал.")
}

fn early_native(here: &Path, text: &str, version: &str) -> bool {
    let fields = release(text);
    if !OLD_VERSIONS.contains(&version) || !is_arch(&fields) {
        return false;
    }
    packages()
        .and_then(|v| verify_install(here, version, &local_packages(&v)))
        .is_ok()
}
fn is_arch(fields: &super::Fields) -> bool {
    fields.get("ID").is_some_and(|s| s == "furros")
        && fields
            .get("ID_LIKE")
            .is_some_and(|s| s.split_whitespace().any(|b| b == "arch"))
}
fn matches_system(version: &str) -> Result<bool> {
    let f = release(&fs::read_to_string(RELEASE)?);
    Ok(is_arch(&f)
        && f.get("VERSION_ID").is_some_and(|v| v == version)
        && ordinary_text(BRAND)? == version)
}

fn sources() -> Result<Sources> {
    let (configured, before) = managed_arch()?;
    ensure(
        !configured.is_empty() && !before.is_empty(),
        "Проверьте подписи и источники [furros]. Пользовательские настройки сохранены.",
    )?;
    let db = checked(&["/usr/bin/pacman-conf", "DBPath"], 20)?;
    let path = Path::new(if db.is_empty() {
        "/var/lib/pacman"
    } else {
        &db
    });
    ensure(
        path.is_absolute() && !path.join("db.lck").try_exists()?,
        "Завершите другую операцию pacman.",
    )?;
    checked(&[PACMAN, "-Dk"], 60)?;
    Ok(before)
}
fn connect(before: &Sources, first: &str) -> Result<Sources> {
    let mut urls = urls_47();
    let pos = urls
        .iter()
        .position(|u| u == first)
        .ok_or("Неподтверждённое зеркало.")?;
    let first = urls.remove(pos);
    urls.insert(0, first);
    let after = source_data("arch", &urls);
    let bytes = |src: &Sources| -> Result<Vec<u8>> {
        src.get(ARCH_LIST)
            .cloned()
            .flatten()
            .ok_or_else(|| err("Нет списка зеркал."))
    };
    backup_before_47(Path::new(ARCH_LIST), &bytes(before)?, &bytes(&after)?)?;
    // Even when the selected list already matches, expire the old database.
    activate(before, &after)?;
    Ok(after)
}

fn run_updater(here: &Path, lock: &File) -> Result<()> {
    let fd = lock.as_raw_fd();
    let mut cmd = Command::new("/usr/bin/bash");
    cmd.arg(here.join("furros-update"))
        .current_dir("/")
        .env("FURROS_KEEP_UPDATE_CHANNEL", "1")
        .env("FURROS_UPDATE_FD", fd.to_string());
    if env::var_os("LANG").is_none_or(|v| v.is_empty()) {
        cmd.env("LANG", "C.UTF-8");
    }
    // Clear CLOEXEC in this child only. The signed updater checks that this
    // descriptor is the locked directory before accepting the handover.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let status = cmd.status()?;
    ensure(status.success(), format!("furros-update: {status}"))
}

fn mark_pending() -> Result<bool> {
    state_dir()?;
    let path = state(PENDING);
    if let Some(saved) = existing(&path)? {
        ensure(saved.is_empty(), "Проверьте состояние перехода.")?;
        Ok(false)
    } else {
        let f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        f.sync_all()?;
        File::open(STATE)?.sync_all()?;
        Ok(true)
    }
}
fn finish_pending() -> Result<()> {
    atomic(&state(PENDING), Some(b""), None)?;
    Ok(())
}
fn inventory() -> Result<Vec<String>> {
    let mut lines: Vec<_> = packages()?.lines().map(String::from).collect();
    lines.sort_unstable();
    ensure(!lines.is_empty(), "Не удалось прочитать список пакетов.")?;
    Ok(lines)
}
fn update(
    here: &Path,
    before: &Sources,
    version: &str,
    pkgs: &Packages,
    first: &str,
) -> Result<()> {
    ensure(
        Command::new(here.join("update_journal"))
            .arg("init")
            .status()?
            .success(),
        "Не удалось открыть журнал обновления.",
    )?;
    let lock = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open("/run/furros-update")?;
    lock.try_lock()
        .map_err(|_| err("Уже идёт системное обновление. Дождитесь его завершения."))?;
    let baseline = inventory()?;
    ensure(
        sources()? == *before
            && matches_system(version)?
            && &local_packages(&baseline.join("\n")) == pkgs,
        "Система изменилась во время проверки. Повторите запуск.",
    )?;
    verify_install(here, version, pkgs)?;
    let started = mark_pending()?;
    let unchanged =
        || inventory().is_ok_and(|s| s == baseline) && matches_system(version).unwrap_or(false);
    let after = match connect(before, first) {
        Ok(after) => after,
        Err(e) => {
            if started && unchanged() && managed_arch().is_ok_and(|(_, sources)| sources == *before)
            {
                finish_pending()?;
            }
            return Err(e);
        }
    };
    let apply = (|| -> Result<()> {
        ensure(
            managed_arch()?.1 == after,
            "pacman не подхватил список зеркал.",
        )?;
        run_updater(here, &lock)?;
        ensure(matches_system(TARGET_47)?, "Переход ещё не завершён.")?;
        verify_install(here, TARGET_47, &local_packages(&packages()?))?;
        sources()?;
        Ok(())
    })();
    if let Err(e) = apply {
        if unchanged() {
            if after != *before {
                activate(&after, before)?;
            }
            if started {
                finish_pending()?;
            }
            eprintln!("Прежние источники сохранены.");
        } else {
            eprintln!("Пакеты изменились. Проверьте furros-update --status и повторите команду.");
        }
        return Err(e);
    }
    finish_pending()?;
    println!("Установлена FurrOS 4.7. Перезагрузитесь. Следующие обновления — furros-update.");
    println!("После перезагрузки проверьте ключи и загрузку командами furros-update --verify-keys и furros-update --verify-boot.");
    Ok(())
}

fn migrate(here: &Path, check: bool) -> Result<()> {
    directory(Path::new(STATE))?;
    if directory(&state("4.2"))? {
        ensure(
            marker("4.2/legacy-boot")?.is_none_or(|v| v == "complete"),
            "Сначала завершите начатый переход загрузчика 4.2.",
        )?;
    }
    let text = fs::read_to_string(RELEASE)?;
    let fields = release(&text);
    let version = fields.get("VERSION_ID").map_or("", String::as_str);
    let journal = directory(&state("4.3"))?;
    let complete = journal && marker("4.3/guided-complete")?.as_deref() == Some("4.3");
    let early = (!journal || complete) && early_native(here, &text, version);
    let stage = stage_47(&text, journal, complete, early)?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let mut guards = vec![];
    for name in [GUARD, "preview-46-reboot", "preview-45-reboot"] {
        guards.push(marker(name)?);
    }
    check_boot_guard(
        &boot,
        &guards
            .iter()
            .map(|g| (false, g.as_deref()))
            .collect::<Vec<_>>(),
    )?;
    if stage == Stage::Legacy {
        return legacy::execute(here, check, boot.trim());
    }
    let pkgs = local_packages(&packages()?);
    verify_install(here, version, &pkgs)?;
    let pending = existing(&state(PENDING))?;
    ensure(
        pending.as_ref().is_none_or(Vec::is_empty),
        "Проверьте состояние перехода.",
    )?;
    if stage == Stage::Current {
        if pending.is_some() {
            println!("Осталась проверка предыдущего перехода. Выполните furros-update --status.");
            if !check {
                ensure(
                    Command::new(UPDATER).status()?.success(),
                    "Проверьте журнал furros-update.",
                )?;
                ensure(
                    matches_system(TARGET_47)?,
                    "Не совпадают версии FurrOS Arch.",
                )?;
                verify_install(here, TARGET_47, &local_packages(&packages()?))?;
                finish_pending()?;
            }
        } else {
            println!("Установлена FurrOS 4.7. Используйте furros-update.");
        }
        return Ok(());
    }
    ensure(
        stage == Stage::Arch && is_arch(&fields),
        "Для этого перехода нужна установленная FurrOS правильной основы.",
    )?;
    let before = sources()?;
    let first = repository::choose(&pkgs, Path::new(ARCH_KEY))?;
    if pkgs.contains_key("nvidia-580xx-utils") {
        println!(
            "Обнаружена NVIDIA 580xx. Совместимость с Xorg будет проверена перед заменой пакетов."
        );
    }
    if check {
        println!("Проверка завершена. Пакеты и список зеркал не изменены.");
        return Ok(());
    }
    print!("Сохраните важные файлы. Для перехода на 4.7 введите 4.7: ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    ensure(answer.trim() == "4.7", "Отменено.")?;
    update(here, &before, version, &pkgs, &first)
}
pub fn run(args: &[String]) -> Result<()> {
    ensure(
        args.is_empty() || args == ["--check"],
        "Допустим только параметр --check.",
    )?;
    check_not_snapshot(&fs::read_to_string("/proc/cmdline")?)?;
    ensure(
        root()
            && env::consts::ARCH == "x86_64"
            && !Path::new("/run/archiso").try_exists()?
            && !Path::new("/usr/share/furros/ubuntu-live").try_exists()?,
        "Запустите через sudo в установленной FurrOS Arch x86_64.",
    )?;
    let lock = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open("/run/furros-migration.lock")?;
    let m = lock.metadata()?;
    ensure(
        m.is_file() && m.uid() == 0 && m.nlink() == 1,
        "Проверьте файл блокировки мигратора.",
    )?;
    lock.try_lock()
        .map_err(|_| err("Другой экземпляр мигратора уже запущен."))?;
    let exe = env::current_exe()?;
    let dir = exe.parent().ok_or("Не найден каталог перехода.")?;
    ensure(directory(dir)?, "Проверьте каталог мигратора.")?;
    migrate(dir, !args.is_empty())
}
