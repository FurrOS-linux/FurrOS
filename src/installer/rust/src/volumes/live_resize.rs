//! Explicit preparation of a detached Windows ISO partition only after RAM boot.
use super::*;
use std::io::{self, IsTerminal};
const G: u64 = 1 << 30;
fn amount(s: &str) -> Result<u64> {
    if s.starts_with('0') || s.len() > 7 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err("invalid size");
    }
    s.parse().ok().filter(|n| *n >= 24).ok_or("invalid size")
}
fn requested(cmd: &str) -> Result<u64> {
    let mut list = cmd
        .split_ascii_whitespace()
        .filter(|s| s.split('=').next() == Some("furros_resize_gib"));
    let arg = list
        .next()
        .and_then(|s| s.split_once('='))
        .ok_or("missing resize request")?;
    if list.next().is_some() {
        return Err("repeated resize request");
    }
    amount(arg.1)
}
fn confirm(
    mut n: u64,
    max: u64,
    size: u64,
    input: &mut impl io::BufRead,
    out: &mut impl Write,
) -> Result<u64> {
    let mut edit = false;
    loop {
        let valid = !edit && (24..=max).contains(&n);
        if valid {
            let _=writeln!(out,"После сжатия раздел Windows составит {:.2} ГиБ. Сжатие сохранится при отмене установки. Нужна резервная копия и питание.\n[1] Выделить {n} ГиБ   [2] Изменить размер   [0] Отмена",size as f64/G as f64-n as f64);
        } else {
            let _ = writeln!(out, "Введи размер от 24 до {max} ГиБ или 0 для отмены.");
        }
        out.flush().map_err(|_| "terminal unavailable")?;
        let mut line = String::new();
        input
            .read_line(&mut line)
            .map_err(|_| "terminal unavailable")?;
        match line.trim() {
            "0" | "" => return Err("Отменено"),
            "1" if valid => return Ok(n),
            "2" if valid => edit = true,
            s if !valid => {
                if let Ok(v) = amount(s) {
                    n = v;
                    edit = false
                }
            }
            _ => (),
        }
    }
}
fn source_row<'a>(table: &'a Value, source: &Value) -> Result<(&'a Value, &'a Value, u64)> {
    let rows = table["partitions"]
        .as_array()
        .ok_or("missing partition table")?;
    let unit = table["sectorsize"]
        .as_u64()
        .filter(|n| matches!(n, 512 | 1024 | 2048 | 4096))
        .ok_or("sector size")?;
    let mut esps = rows.iter().filter(|p| {
        p["type"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("c12a7328-f81f-11d2-ba4b-00a0c93ec93b"))
    });
    let mut parts = rows.iter().filter(|p| p["node"] == source["source"]);
    let esp = esps.next().ok_or("missing ESP")?;
    let part = parts.next().ok_or("missing Windows partition")?;
    let uuid = source["partuuid"].as_str().ok_or("missing partuuid")?;
    let size = part["size"]
        .as_u64()
        .and_then(|v| v.checked_mul(unit))
        .ok_or("invalid partition size")?;
    let start = part["start"].as_u64().ok_or("missing start")?;
    let align = (1 << 20) / unit;
    if table["label"] != "gpt"
        || table["device"] != source["disk"]
        || esps.next().is_some()
        || parts.next().is_some()
        || esp["node"] == part["node"]
        || !part["uuid"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(uuid))
        || source["size"] != size
        || start % align != 0
        || size % (1 << 20) != 0
    {
        return Err("unexpected Windows layout");
    }
    Ok((&esp["node"], part, unit))
}
fn prepare(n: u64) -> Result<()> {
    let source = keep_windows::detect()?.ok_or("Windows RAM boot not verified")?;
    let disk = device(&source["disk"])?;
    let path = device(&source["source"])?;
    let before = table(disk)?;
    let (efi, row, unit) = source_row(&before, &source)?;
    let esp = device(efi)?;
    let mut plan = json!({"mode":"alongside","disk":disk,"esp":esp,"shrink":{"part":path}});
    let mut targets = Targets::capture(&plan, &json!({"targets":[disk,esp,path]}), false)?;
    let mut out = io::stdout().lock();
    shared::windows(disk, None, &mut out)?;
    child(efi, disk)?;
    shared::inspect_esp(esp, &probe::info(efi)?, true)?;
    let gap = probe::free(&source["disk"])?;
    if gap["unit"] != unit {
        return Err("invalid geometry");
    }
    if gap["bytes"].as_u64().unwrap_or_default() >= crate::disk::MIN {
        let _ = writeln!(
            out,
            "На диске уже есть неразмеченное место. Сжатие пропущено."
        );
        return Ok(());
    }
    unused(path)?;
    let size = source["size"].as_u64().ok_or("missing size")?;
    let max = size.saturating_sub(shrink::minimum(path, false)?.saturating_add(20 * G)) / G;
    if max < 24 {
        return Err("Недостаточно места после проверки NTFS.");
    }
    let give = confirm(n, max, size, &mut io::stdin().lock(), &mut out)? * G;
    plan["shrink"]["bytes"] = json!(give);
    targets.verify()?;
    if table(disk)? != before {
        return Err("partition table changed");
    }
    shared::windows(disk, None, &mut out)?;
    shared::inspect_esp(esp, &probe::info(efi)?, true)?;
    crate::firmware::for_install()?.require_shared()?;
    shrink::resize(&plan, &mut targets, &mut out, Some(&source))?;
    let mut expected = source.clone();
    expected["size"] = json!(size - give);
    expected["device"] = json!(targets.source_number(&source)?);
    let first = row["start"]
        .as_u64()
        .and_then(|v| v.checked_add((size - give) / unit))
        .ok_or("invalid gap")?;
    let gap = probe::free(&source["disk"])?;
    if keep_windows::detect()?.as_ref() != Some(&expected)
        || gap["range"][0] != first
        || gap["bytes"].as_u64().unwrap_or_default() < give
    {
        return Err("check Windows partition and freed space");
    }
    Ok(())
}
pub fn start() -> Result<()> {
    if !cfg!(target_os = "linux")
        || !Path::new("/sys/firmware/efi").is_dir()
        || !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
    {
        return Err("interactive UEFI Live required");
    }
    #[cfg(target_os = "linux")]
    let _guard = crate::workflow::lock()?;
    let marker = Path::new("/run/furros-resize-complete");
    crate::recovery::require_clear()?;
    if marker.exists() {
        return Err("resize already completed");
    }
    let cmd = std::fs::read_to_string("/proc/cmdline").map_err(|_| "missing cmdline")?;
    let size = requested(&cmd)?;
    crate::firmware::for_install()?.require_shared()?;
    prepare(size)?;
    std::fs::File::create_new(marker).map_err(|_| "cannot record completion")?;
    if crate::recovery::status()? == Some("windows-resize") {
        crate::recovery::clear()?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_in_only() {
        for v in [
            "",
            "23",
            "+24",
            "024",
            "24 furros_resize_gib=24",
            "99999999",
        ] {
            assert!(requested(&format!("furros_resize_gib={v}")).is_err())
        }
        assert_eq!(requested("quiet furros_resize_gib=317").unwrap(), 317);
    }
    #[test]
    fn explicit_confirmation() {
        let ask = |s: &str| confirm(500, 90, 120 * G, &mut s.as_bytes(), &mut vec![]);
        assert!(ask("1\n").is_err());
        assert!(ask("56\n0\n").is_err());
        assert_eq!(ask("500\n31\n2\n64\n1\n").unwrap(), 64);
    }
    #[test]
    fn source_must_match() {
        let src = json!({"disk":"/dev/vda","source":"/dev/vda3","partuuid":"AB","size":80*G});
        let mut t = json!({"device":"/dev/vda","label":"gpt","sectorsize":512,"partitions":[{"node":"/dev/vda1","type":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b"},{"node":"/dev/vda3","start":2048,"size":80*G/512,"uuid":"ab"}]});
        assert!(source_row(&t, &src).is_ok());
        t["partitions"][1]["uuid"] = json!("cd");
        assert!(source_row(&t, &src).is_err());
    }
}
