//! Standalone Qt view used when the main desktop settings application is unavailable.
use furros_update_tools::{desktop::*, executable, root, run};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const LOADER_GUID: &str = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const EFI: &str = "/sys/firmware/efi/efivars";
const TIMEOUTS: [&str; 5] = ["5", "10", "20", "30", "60"];
const BOOTCTL: &str = "/usr/bin/bootctl";
const PKEXEC: &str = "/usr/bin/pkexec";
const CENTER: &str = "/usr/lib/furros/update-center/center";
const ASSISTANT: &str = "/usr/share/applications/btrfs-assistant.desktop";

fn loader_var(dir: &Path, name: &str) -> String {
    let mut bytes = vec![];
    let result = File::open(dir.join(format!("{name}-{LOADER_GUID}")))
        .and_then(|f| f.take(65537).read_to_end(&mut bytes));
    if result.is_err() || bytes.len() <= 4 || bytes.len() > 65536 || bytes.len() % 2 != 0 {
        return String::new();
    }
    let raw: Vec<u16> = bytes[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    String::from_utf16(&raw)
        .unwrap_or_default()
        .trim_end_matches('\0')
        .to_owned()
}

fn entries(dir: &Path) -> Option<Vec<(&'static str, &'static str)>> {
    if !loader_var(dir, "LoaderInfo").starts_with("FurrBoot ") {
        return None;
    }
    let options = loader_var(dir, "LoaderEntries");
    if options.is_empty() {
        return None;
    }
    let mut rows = vec![("", "boot_reset")];
    for pair in [("furros.conf", "FurrOS"), ("auto-windows", "Windows")] {
        if options.split('\0').any(|s| s == pair.0) {
            rows.push(pair);
        }
    }
    Some(rows)
}

fn boot_options(dir: &Path) -> Value {
    let Some(entries) = entries(dir) else {
        return Value::Null;
    };
    let defaults = entries
        .into_iter()
        .map(|(key, label)| {
            json!([
                key,
                if key.is_empty() {
                    tr(label)
                } else {
                    label.to_owned()
                }
            ])
        })
        .collect::<Vec<_>>();
    let mut durations = vec![json!(["", tr("boot_reset")])];
    durations.extend(TIMEOUTS.map(|v| json!([v, tr("boot_seconds").replace("{}", v)])));
    json!([
        {"field":"default","value":loader_var(dir,"LoaderEntryDefault"),"choices":defaults},
        {"field":"timeout","value":loader_var(dir,"LoaderConfigTimeout"),"choices":durations}
    ])
}

fn boot_command(dir: &Path, field: &str, value: &str) -> Value {
    let Some(entries) = entries(dir) else {
        return Value::Null;
    };
    match field {
        "default" if entries.iter().any(|entry| entry.0 == value) => {
            json!([PKEXEC, BOOTCTL, "set-default", value])
        }
        "timeout" if value.is_empty() || TIMEOUTS.contains(&value) => {
            json!([PKEXEC, BOOTCTL, "set-timeout", value])
        }
        _ => Value::Null,
    }
}

fn terminal(action: &str, preference: &str, can_run: impl Fn(&str) -> bool) -> Value {
    let terms = [
        ("alacritty", "-e"),
        ("kitty", "--"),
        ("foot", "-e"),
        ("konsole", "-e"),
        ("kgx", "--"),
        ("gnome-terminal", "--"),
        ("xfce4-terminal", "-x"),
        ("mate-terminal", "-x"),
        ("qterminal", "-e"),
        ("deepin-terminal", "-e"),
        ("cosmic-term", "-e"),
        ("xterm", "-e"),
        ("x-terminal-emulator", "-e"),
    ];
    let preferred = Path::new(preference)
        .file_name()
        .and_then(|p| p.to_str())
        .unwrap_or("");
    for command in [
        preferred,
        "x-terminal-emulator",
        "konsole",
        "xfce4-terminal",
    ]
    .into_iter()
    .chain(terms.iter().map(|(k, _)| *k))
    {
        if let Some((name, flag)) = terms.iter().find(|(k, _)| *k == command) {
            let path = format!("/usr/bin/{name}");
            if can_run(&path) {
                return json!([path, flag, CENTER, action]);
            }
        }
    }
    Value::Null
}

fn launch(action: &str) -> Value {
    terminal(
        action,
        &std::env::var("TERMINAL").unwrap_or_default(),
        |p| executable(p),
    )
}
fn snapshots() -> Value {
    if !root() {
        if executable("/usr/bin/gio") && Path::new(ASSISTANT).is_file() {
            return json!({"title":tr("snapshot_manager"),"command":["/usr/bin/gio","launch",ASSISTANT]});
        }
        if executable(SNAPPER) {
            let cmd = launch("--snapshots");
            if !cmd.is_null() {
                return json!({"title":tr("list_snapshots"),"command":cmd});
            }
        }
    }
    Value::Null
}

fn inspect(check: bool) -> Value {
    let state = probe().unwrap_or("unknown");
    let available = matches!(state, "arch" | "ubuntu");
    let mut message = tr(state);
    let mut details = String::new();
    if check && available {
        let mut result = tr("check_failed");
        if let Ok(o) = run(&[UPDATER, "--check"], 90) {
            let out = String::from_utf8_lossy(&o.stdout);
            let n = out.trim();
            if o.status.success() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                result = tr("count").replace("{}", n);
            } else if !o.status.success() {
                details = String::from_utf8_lossy(&o.stderr)
                    .trim()
                    .chars()
                    .take(4000)
                    .collect();
            }
        }
        message.push_str("\n\n");
        message.push_str(&result);
    }
    let drivers = match state {
        "arch" if executable("/usr/local/bin/furros-drivers") => {
            json!(["/usr/local/bin/furros-drivers"])
        }
        "ubuntu" if executable("/usr/bin/ubuntu-drivers") => {
            json!(["/usr/bin/ubuntu-drivers", "devices"])
        }
        _ => Value::Null,
    };
    json!({"text": message, "details":details,"available":available,"link": matches!(state,"migration"|"no_repo"|"signatures"),
           "drivers":drivers, "boot": available && executable(BOOTCTL) && executable(PKEXEC) && entries(Path::new(EFI)).is_some()})
}

fn initial() -> Value {
    let words: Value =
        serde_json::from_str(include_str!("../copy.json")).expect("embedded messages");
    let labels: serde_json::Map<String, Value> = words
        .as_object()
        .unwrap()
        .keys()
        .map(|k| (k.clone(), json!(tr(k))))
        .collect();
    let mut shortcuts = vec![];
    for (name, paths) in [
        ("appearance", &["/usr/local/bin/furros-customization"][..]),
        (
            "apps",
            &[
                "/usr/bin/plasma-discover",
                "/usr/bin/gnome-software",
                "/usr/bin/pamac-manager",
            ][..],
        ),
    ] {
        if let Some(path) = paths.iter().find(|p| executable(p)) {
            shortcuts.push(json!({"label":tr(name),"path":path}));
        }
    }
    json!({"labels":labels,"tools":shortcuts,"migration":"https://github.com/FurrOS-linux/FurrOS/tree/main/tools/migration",
        "mirrors":"https://furros.xyz/downloads/status/index.html"})
}

fn handle(cmd: &str, value: &str) -> Value {
    match cmd {
        "init" => initial(),
        "probe" => inspect(false),
        "check" => inspect(true),
        "install" => launch("--terminal"),
        "snapshots" => snapshots(),
        "boot" => boot_options(Path::new(EFI)),
        "default" | "timeout" => boot_command(Path::new(EFI), cmd, value),
        _ => Value::Null,
    }
}

// Qt passes NUL-terminated UTF-8 strings and copies the response before release.
#[no_mangle]
unsafe extern "C" fn furros_dialog_query(op: *const c_char, value: *const c_char) -> *mut c_char {
    std::panic::catch_unwind(|| {
        let op = CStr::from_ptr(op).to_string_lossy();
        let data = CStr::from_ptr(value).to_string_lossy();
        CString::new(json!({"value":handle(&op,&data)}).to_string())
            .unwrap()
            .into_raw()
    })
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn furros_dialog_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p))
    }
}
extern "C" {
    fn furros_update_view(argc: i32, argv: *mut *mut c_char) -> i32;
}
fn main() {
    furros_update_tools::show_version!();
    use std::os::unix::ffi::OsStrExt;
    let mut args = std::env::args_os()
        .map(|v| CString::new(v.as_bytes()).unwrap().into_bytes_with_nul())
        .collect::<Vec<_>>();
    let mut ptrs = args
        .iter_mut()
        .map(|s| s.as_mut_ptr().cast::<c_char>())
        .collect::<Vec<_>>();
    ptrs.push(std::ptr::null_mut());
    let exit = unsafe { furros_update_view(args.len() as i32, ptrs.as_mut_ptr()) };
    std::process::exit(exit);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_terminal_argument_lists() {
        let v = terminal("--terminal", "/usr/bin/kitty", |_| true);
        assert_eq!(v, json!(["/usr/bin/kitty", "--", CENTER, "--terminal"]));
        let v = terminal("--snapshots", "custom", |p| p.ends_with("/xfce4-terminal"));
        assert_eq!(
            v,
            json!(["/usr/bin/xfce4-terminal", "-x", CENTER, "--snapshots"])
        );
        assert!(terminal("--terminal", "kitty", |_| false).is_null());
    }
    #[test]
    fn firmware_choices_are_refreshed_before_confirmation() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let set = |k: &str, v: &str| {
            let mut data = vec![7, 0, 0, 0];
            data.extend(v.encode_utf16().flat_map(u16::to_le_bytes));
            std::fs::write(p.join(format!("{k}-{LOADER_GUID}")), data).unwrap();
        };
        assert!(boot_options(p).is_null());
        set("LoaderInfo", "FurrBoot 1\0");
        assert!(boot_options(p).is_null());
        set("LoaderEntries", "furros.conf\0auto-windows\0other\0");
        set("LoaderEntryDefault", "auto-windows\0");
        let choices = boot_options(p);
        assert_eq!(choices[0]["value"], "auto-windows");
        assert_eq!(choices[0]["choices"].as_array().unwrap().len(), 3);
        assert_eq!(choices[1]["choices"].as_array().unwrap().len(), 6);
        for v in ["", "5", "10", "20", "30", "60"] {
            assert_eq!(
                boot_command(p, "timeout", v),
                json!([PKEXEC, BOOTCTL, "set-timeout", v])
            );
        }
        assert!(boot_command(p, "timeout", "3").is_null());
        assert!(boot_command(p, "default", "other").is_null());
        assert_eq!(
            boot_command(p, "default", "auto-windows"),
            json!([PKEXEC, BOOTCTL, "set-default", "auto-windows"])
        );
        set("LoaderEntries", "furros.conf");
        assert!(boot_command(p, "default", "auto-windows").is_null());
        set("LoaderInfo", "unknown");
        assert!(boot_command(p, "timeout", "5").is_null());
        set("LoaderInfo", &"x".repeat(33000));
        assert_eq!(loader_var(p, "LoaderInfo"), "");
    }
}
