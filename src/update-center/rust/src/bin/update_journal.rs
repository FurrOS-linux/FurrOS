use chrono::{Local, TimeZone};
use furros_update_tools::{atomic, err, root, Result};
use serde_json::{json, Value};
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
const LOCK: &str = "/run/furros-update";
const CHANNEL_LOCK: &str = "/run/furros-release-channel.lock";
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
const STATE: &str = "/var/lib/furros-update";
const LIMIT: usize = 30;
fn now() -> i64 {
    Local::now().timestamp()
}
fn boot() -> Result<String> {
    Ok(fs::read_to_string(BOOT_ID)?.trim().to_owned())
}
fn read_record(p: &Path, default: Value) -> Result<Value> {
    let meta = match fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(default),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err(err(format!("Invalid journal file {}", p.display())));
    }
    let value: Value = serde_json::from_slice(&fs::read(p)?)?;
    if !(default.is_object() && value.is_object() || default.is_array() && value.is_array()) {
        return Err(err(format!("Invalid update record {}", p.display())));
    }
    Ok(value)
}
fn save(path: &Path, v: &Value) -> Result<()> {
    let mut data = furros_update_tools::record_json(v)?.into_bytes();
    data.push(b'\n');
    atomic(path, &data, 0o644)
}
fn history(state: &Path) -> Result<Vec<Value>> {
    let latest = read_record(&state.join("last.json"), json!({}))?;
    let past = read_record(&state.join("history.json"), json!([]))?;
    let ident = latest.get("id").cloned();
    let mut v = vec![];
    if latest.as_object().is_some_and(|x| !x.is_empty()) {
        v.push(latest)
    }
    v.extend(
        past.as_array()
            .unwrap()
            .iter()
            .filter(|x| x.is_object() && x.get("id").cloned() != ident)
            .cloned(),
    );
    v.truncate(LIMIT);
    Ok(v)
}
fn summary(entry: &Value, current_boot: &str) -> Result<String> {
    let ts = entry["started"].as_i64().unwrap_or(0);
    let when = Local
        .timestamp_opt(ts, 0)
        .single()
        .ok_or_else(|| err("invalid time"))?
        .format("%Y-%m-%d %H:%M");
    let mut status = entry["result"]
        .as_str()
        .ok_or_else(|| err("invalid result"))?;
    if status == "running" && entry["boot_id"].as_str() != Some(current_boot) {
        status = "interrupted before reboot";
    }
    let base = entry["base"].as_str().ok_or_else(|| err("invalid base"))?;
    let empty = vec![];
    let stages = entry["stages"].as_array().unwrap_or(&empty);
    let mut v = vec![when.to_string(), base.to_owned(), status.to_owned()];
    for k in ["status", "signal"] {
        if let Some(value) = entry.get(k) {
            v.push(format!(
                "{}={}",
                if k == "status" { "code" } else { k },
                value
            ));
        }
    }
    if let Some(last) = stages.last() {
        if let Some(name) = last["name"].as_str() {
            v.push(format!("last={name}"));
        }
    }
    for s in stages {
        if let Some(name) = s["name"].as_str() {
            if ["snapshot", "channel"].contains(&name) {
                if let Some(d) = s["details"].get(0).and_then(Value::as_str) {
                    v.push(format!("{name}={d}"));
                }
            }
        }
    }
    Ok(v.join("  "))
}
fn initialize() -> Result<()> {
    for dir in [LOCK, STATE] {
        match fs::create_dir(dir) {
            Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(err(format!("Unsafe update directory: {dir}")));
        }
    }
    // O_RDONLY|O_CREAT is intentional: never truncate the lock.
    use std::ffi::CString;
    use std::os::fd::FromRawFd;
    let lock = CString::new(CHANNEL_LOCK)?;
    let fd = unsafe {
        libc::open(
            lock.as_ptr(),
            libc::O_CREAT | libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW,
            0o644,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let file = unsafe { fs::File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != 0 || meta.nlink() != 1 || meta.len() != 0 {
        return Err(err(format!("Unexpected channel lock: {CHANNEL_LOCK}")));
    }
    if meta.mode() & 0o7777 != 0o644 {
        file.set_permissions(fs::Permissions::from_mode(0o644))?
    }
    Ok(())
}
fn execute(args: &[String]) -> Result<()> {
    let state = Path::new(STATE);
    let journal = state.join("last.json");
    let action = args
        .first()
        .ok_or_else(|| err("Expected init, begin, acknowledge, stage, finish, status or history"))?
        .as_str();
    if action == "history" {
        let records = history(state)?;
        if records.is_empty() {
            println!("No update history.")
        } else {
            let b = boot()?;
            for e in records {
                println!("{}", summary(&e, &b)?);
            }
        }
        return Ok(());
    }
    if action == "status" {
        if let Some(data) = furros_update_tools::checked_read(&journal)? {
            println!("{}", String::from_utf8(data)?)
        } else {
            println!("No update journal.")
        }
        return Ok(());
    }
    if !root() {
        return Err(err("The update journal requires root."));
    }
    if action == "init" {
        return initialize();
    }
    let mut r = read_record(&journal, json!({}))?;
    match action {
        "acknowledge" => {
            if matches!(r["result"].as_str(), Some("running" | "recovery-required")) {
                r["result"] = json!("acknowledged");
                r["ended"] = json!(now());
                save(&journal, &r)?;
            }
            return Ok(());
        }
        "begin" => {
            match r["result"].as_str() {
                Some("recovery-required") => return Err(err(concat!(
                    "Boot verification failed. Repair the reported problem before rebooting, ",
                    "then run furros-update --acknowledge-interrupted."))),
                Some("running") => return Err(err(concat!(
                    "Previous update was interrupted. Run furros-update --status, ",
                    "inspect the package manager and boot files, then use --acknowledge-interrupted."))),
                _ => ()
            }
            if args.len() != 3 {
                return Err(err("Expected operation ID and base"));
            }
            if r.as_object().is_some_and(|v| !v.is_empty()) {
                let mut h = history(state)?;
                h.truncate(LIMIT - 1);
                save(&state.join("history.json"), &json!(h))?
            }
            return save(
                &journal,
                &json!({"id":args[1],"base":args[2],"boot_id":boot()?,"result":"running","stages":[],"started":now()}),
            );
        }
        "stage" | "finish" => (),
        _ => return Err(err("Unknown journal action")),
    }
    if r["id"].as_str() != args.get(1).map(String::as_str) || r["result"] != "running" {
        return Err(err("Update journal does not match the running operation."));
    }
    if action == "stage" {
        let name = args.get(2).ok_or_else(|| err("Missing stage"))?;
        r["stages"]
            .as_array_mut()
            .ok_or_else(|| err("invalid stages"))?
            .push(json!({"name":name,"details":args[3..],"time":now()}));
    } else {
        if args.len() != 3 {
            return Err(err("Expected exit status"));
        }
        let status: i64 = args[2].parse()?;
        let last = r["stages"]
            .as_array()
            .and_then(|v| v.last())
            .and_then(|v| v["name"].as_str());
        let result = if status == 0 {
            "success"
        } else if matches!(
            last,
            Some("boot-check-start" | "initramfs" | "dkms" | "furrboot" | "boot-mounts")
        ) {
            "recovery-required"
        } else {
            "failed"
        };
        r["result"] = json!(result);
        r["status"] = json!(status);
        r["ended"] = json!(now());
        if status >= 128 {
            r["signal"] = json!(status - 128);
        }
    }
    save(&journal, &r)
}
const USAGE: &str = "usage: update_journal [-h]\n                      {init,begin,acknowledge,stage,finish,status,history}\n                      [values ...]";
const ACTIONS: &[&str] = &[
    "init",
    "begin",
    "acknowledge",
    "stage",
    "finish",
    "status",
    "history",
];
fn invalid(message: &str) -> ! {
    eprintln!("{USAGE}\nupdate_journal: error: {message}");
    std::process::exit(2)
}
fn main() {
    furros_update_tools::show_version!();
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let until = args.iter().position(|a| a == "--").unwrap_or(args.len());
    if args[..until]
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        println!("{USAGE}\n\nPersist the last FurrOS update stage without modifying package-manager locks.\n\npositional arguments:\n  {{init,begin,acknowledge,stage,finish,status,history}}\n  values\n\noptions:\n  -h, --help            show this help message and exit");
        return;
    }
    if until < args.len() {
        args.remove(until);
    }
    let Some(action) = args.first() else {
        invalid("the following arguments are required: action")
    };
    if !ACTIONS.contains(&action.as_str()) {
        invalid(&format!(
            "argument action: invalid choice: '{action}' (choose from '{}')",
            ACTIONS.join("', '")
        ));
    }
    if let Err(e) = execute(&args) {
        let msg = e.to_string();
        if [
            "The update journal requires root.",
            "Previous update was interrupted.",
            "Boot verification failed.",
            "Update journal does not match",
            "Unsafe update directory:",
            "Unexpected channel lock:",
        ]
        .iter()
        .any(|s| msg.starts_with(s))
        {
            eprintln!("{msg}");
        } else {
            eprintln!("Could not read or write the update journal. {msg}");
        }
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_deduplicates() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        save(&p.join("last.json"), &json!({"id":"a"})).unwrap();
        save(&p.join("history.json"), &json!([{"id":"a"},{"id":"b"}])).unwrap();
        assert_eq!(history(p).unwrap().len(), 2);
    }
    #[test]
    fn summary_marks_reboot() {
        let s=summary(&json!({"started":0,"base":"arch","result":"running","boot_id":"old","stages":[{"name":"snapshot","details":["9"]}]}),"new").unwrap();
        assert!(s.contains("interrupted before reboot") && s.contains("snapshot=9"));
    }
}
