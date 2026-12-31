use chrono::{Local, NaiveDate};
use furros_update_tools::{atomic, err, executable, root, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const UPDATER: &str = "/usr/local/bin/furros-update";
const YAY: &str = "/usr/bin/yay";
const FLATPAK: &str = "/usr/bin/flatpak";
fn probe(args: &[&str], timeout: u32) -> Result<Vec<String>> {
    let o = Command::new("/usr/bin/timeout")
        .args(["-k", "3", &timeout.to_string()])
        .args(args)
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()?;
    if args[0] == YAY && o.status.code() == Some(1) && o.stdout.is_empty() && o.stderr.is_empty() {
        return Ok(vec![]);
    }
    if !o.status.success() {
        return Err(err("incomplete check"));
    }
    let stderr = String::from_utf8(o.stderr)?;
    let lower = stderr.to_lowercase();
    if (args[0] == YAY && !stderr.trim().is_empty())
        || ["error:", "warning:", "failed to"]
            .iter()
            .any(|w| lower.contains(w))
    {
        return Err(err("incomplete check"));
    }
    Ok(String::from_utf8(o.stdout)?
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .collect())
}
fn pacman() -> Result<Value> {
    let rows = probe(&[UPDATER, "--check"], 75)?;
    if rows.len() != 1 || rows[0].is_empty() || !rows[0].bytes().all(|c| c.is_ascii_digit()) {
        return Err(err("invalid count"));
    }
    Ok(json!(rows[0].parse::<u64>()?))
}
fn aur() -> Result<Value> {
    if !executable(YAY) {
        return Ok(json!("missing"));
    }
    if root() {
        return Ok(json!("skipped"));
    }
    let rows = probe(&[YAY, "-Qua", "--quiet", "--color", "never"], 40)?;
    if rows
        .iter()
        .any(|s| !s.is_ascii() || s.chars().any(char::is_whitespace))
    {
        return Err(err("invalid AUR response"));
    }
    Ok(json!(rows.into_iter().collect::<HashSet<_>>().len()))
}
fn flatpak(scope: &str) -> Result<Value> {
    if !executable(FLATPAK) {
        return Ok(json!("missing"));
    }
    if scope == "--user" && root() {
        return Ok(json!("skipped"));
    }
    let remotes = probe(
        &[
            FLATPAK,
            "remotes",
            scope,
            "--show-disabled",
            "--columns=name,options",
        ],
        40,
    )?;
    if remotes.is_empty() {
        return Ok(json!("unconfigured"));
    }
    if remotes.iter().all(|r| {
        r.split_once('\t')
            .map(|(_, x)| x.split(',').any(|v| v == "disabled"))
            .unwrap_or(false)
    }) {
        return Ok(json!("disabled"));
    }
    let rows = probe(
        &[
            FLATPAK,
            "remote-ls",
            scope,
            "--updates",
            "--columns=application,arch,branch",
        ],
        40,
    )?;
    if rows.iter().any(|r| r.split('\t').count() != 3) {
        return Err(err("invalid Flatpak response"));
    }
    Ok(json!(rows.into_iter().collect::<HashSet<_>>().len()))
}
fn report() -> BTreeMap<String, Value> {
    type Probe = fn() -> Result<Value>;
    let tasks: [(&str, Probe); 4] = [
        ("pacman", pacman),
        ("aur", aur),
        ("flatpak-user", || flatpak("--user")),
        ("flatpak-system", || flatpak("--system")),
    ];
    std::thread::scope(|s| {
        let hs: Vec<_> = tasks
            .into_iter()
            .map(|(k, f)| (k, s.spawn(move || f().unwrap_or(json!("unavailable")))))
            .collect();
        hs.into_iter()
            .map(|(k, h)| (k.to_owned(), h.join().unwrap_or(json!("unavailable"))))
            .collect()
    })
}
fn location(env: &str, fallback: &str) -> Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| err("HOME is unset"))?;
    let fallback = Path::new(&home).join(fallback);
    let path = std::env::var_os(env)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(fallback);
    Ok(path.join("furros"))
}
fn replace(p: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let mut d = fs::DirBuilder::new();
    d.recursive(true)
        .mode(0o700)
        .create(p.parent().ok_or_else(|| err("invalid path"))?)?;
    atomic(p, format!("{text}\n").as_bytes(), 0o600)
}
fn due(frequency: &str, today: NaiveDate, last: Option<NaiveDate>) -> Result<&'static str> {
    let period = match frequency {
        "daily" => 1,
        "weekly" => 7,
        "off" => return Ok("skip"),
        _ => return Err(err("unknown update frequency")),
    };
    Ok(if let Some(last) = last {
        let elapsed = (today - last).num_days();
        if (0..period).contains(&elapsed) {
            "skip"
        } else {
            "check"
        }
    } else {
        "check"
    })
}
fn schedule(action: &str, today: NaiveDate) -> Result<String> {
    if root() {
        return Err(err("configure notifications as the desktop user"));
    }
    let pref = location("XDG_CONFIG_HOME", ".config")?.join("update-frequency");
    let stamp = location("XDG_STATE_HOME", ".local/state")?.join("last-update-check");
    if ["daily", "weekly", "off"].contains(&action) {
        replace(&pref, action)?;
        return Ok(action.into());
    }
    if action == "record" {
        replace(&stamp, &today.format("%Y-%m-%d").to_string())?;
        return Ok(String::new());
    }
    if !["schedule", "due"].contains(&action) {
        return Err(err("invalid schedule"));
    }
    let f = match fs::read_to_string(pref) {
        Ok(v) => v.trim().to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "daily".into(),
        Err(e) => return Err(e.into()),
    };
    if !["daily", "weekly", "off"].contains(&f.as_str()) {
        return Err(err("unknown update frequency"));
    }
    if action == "schedule" {
        return Ok(f);
    }
    let last = match fs::read_to_string(stamp) {
        Ok(v) => NaiveDate::parse_from_str(v.trim(), "%Y-%m-%d").ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    Ok(due(&f, today, last)?.into())
}
fn main() {
    furros_update_tools::show_version!();
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.len() != 1 {
        std::process::exit(2)
    }
    if a[0] == "--sources" || a[0] == "--sources-json" {
        let m = report();
        if a[0] == "--sources-json" {
            println!(
                "{}",
                furros_update_tools::record_json(&json!(m)).expect("source report")
            );
            return;
        }
        for k in ["pacman", "aur", "flatpak-user", "flatpak-system"] {
            let v = &m[k];
            println!(
                "{k:<16} {}",
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string())
            );
        }
        std::process::exit(i32::from(m.values().any(|v| v == "unavailable")))
    }
    match schedule(&a[0], Local::now().date_naive()) {
        Ok(v) => {
            if !v.is_empty() {
                println!("{v}")
            }
        }
        Err(e) => {
            eprintln!("FurrOS: {e}");
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedules() {
        let a = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let b = NaiveDate::from_ymd_opt(2026, 1, 8).unwrap();
        assert_eq!(due("daily", a, Some(a)).unwrap(), "skip");
        assert_eq!(due("weekly", b, Some(a)).unwrap(), "check");
        assert_eq!(due("off", a, None).unwrap(), "skip");
        assert_eq!(due("daily", a, Some(b)).unwrap(), "check");
    }
}
