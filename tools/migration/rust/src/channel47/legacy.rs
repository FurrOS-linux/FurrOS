//! The early boot conversion remains pinned to the original signed payload.
use super::{
    atomic, checked, ensure, err, existing, fs, state, state_dir, Command, File, Path, PathBuf,
    Result, GUARD,
};
use crate::LEGACY_SHA256;
use std::{
    collections::BTreeSet,
    io::{Read, Seek, SeekFrom},
};
const LOGS: &str = "/var/log/furros-migration";
fn logs() -> BTreeSet<PathBuf> {
    if !fs::symlink_metadata(LOGS).is_ok_and(|m| m.is_dir()) {
        return BTreeSet::new();
    }
    fs::read_dir(LOGS)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            (name.starts_with("migration-")
                && name.ends_with(".log")
                && entry.file_type().ok()?.is_file())
            .then(|| entry.path())
        })
        .collect()
}
fn reason(path: &Path) -> Result<Option<String>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(file.metadata()?.len().saturating_sub(8192)))?;
    let mut buffer = Vec::new();
    file.take(8192).read_to_end(&mut buffer)?;
    let lines = String::from_utf8_lossy(&buffer);
    if !lines.contains("ERROR Migration stopped") {
        return Ok(None);
    }
    Ok(lines.trim().lines().last().map(|line| {
        line.strip_prefix("MigrationError: ")
            .unwrap_or(line)
            .chars()
            .filter(|c| !c.is_control())
            .take(800)
            .collect()
    }))
}
pub(super) fn execute(here: &Path, check: bool, boot: &str) -> Result<()> {
    let script = here.join("legacy.sh");
    ensure(
        fs::symlink_metadata(&script)?.is_file()
            && checked(
                &[
                    "/usr/bin/sha256sum",
                    "--",
                    script.to_str().ok_or("Недопустимый путь")?,
                ],
                120,
            )?
            .split_whitespace()
            .next()
                == Some(LEGACY_SHA256),
        "Неверная сумма компонента перехода.",
    )?;
    println!("Подготовка загрузчика старой системы для перехода на 4.7.");
    let before = logs();
    let mut cmd = Command::new("/usr/bin/bash");
    cmd.arg(script);
    if check {
        cmd.arg("--check");
    }
    match cmd.status()?.code() {
        Some(0) if check => return Ok(()),
        Some(0) => {}
        Some(20) => {
            return Err(err(
                "Ожидается загрузка через FurrBoot. После неё повторите команду.",
            ))
        }
        Some(21) => return Ok(()),
        other => {
            let mut message = format!("Переход на 4.3 остановлен (код {}).", other.unwrap_or(-1));
            let created = logs().difference(&before).cloned().collect::<Vec<_>>();
            if let [log] = created.as_slice() {
                if let Ok(Some(v)) = reason(log) {
                    message.push_str(&format!("\nПричина: {v}"));
                }
                message.push_str(&format!("\nЖурнал этого запуска: {}", log.display()));
            } else {
                message.push_str("\nСохраните строки выше, начиная с первой ошибки.");
            }
            return Err(err(message));
        }
    }
    state_dir()?;
    let guard = state(GUARD);
    atomic(
        &guard,
        existing(&guard)?.as_deref(),
        Some(format!("{boot}\n").as_bytes()),
    )?;
    println!("Перезагрузитесь и повторите эту команду. Если нужен штатный Linux, выберите Other kernels → Standard kernel (linux).");
    Ok(())
}
