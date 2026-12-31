//! Compare installed Flatpak refs without starting apps or contacting remotes.
use super::{boot, command, home, read_value};
use std::collections::BTreeSet;
use std::path::Path;

const LIMIT: usize = 1024 * 1024;
const FLATPAK: &str = "/usr/bin/flatpak";
const MESSAGES: &str = include_str!("../../../resources/apps.json");

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    system: usize,
    user: usize,
    other: usize,
    missing: usize,
}

fn runtime(value: &str) -> Option<&str> {
    let value = value.strip_prefix("runtime/").unwrap_or(value);
    let mut parts = value.split('/');
    for _ in 0..3 {
        let part = parts.next()?;
        if part.is_empty() || part.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
    }
    parts.next().is_none().then_some(value)
}

fn count(apps: &str, runtimes: &str) -> Option<Counts> {
    // A user installation can depend on a system runtime. Match the entire
    // ref across visible installations, including branch and architecture.
    let available: BTreeSet<_> = runtimes.lines().map(runtime).collect::<Option<_>>()?;
    let mut counts = Counts::default();
    for row in apps.lines() {
        let (required, scope) = row.split_once('\t')?;
        match scope {
            "system" => counts.system += 1,
            "user" => counts.user += 1,
            _ if scope.trim().is_empty() || scope.chars().any(char::is_control) => return None,
            _ => counts.other += 1,
        }
        if !available.contains(runtime(required)?) {
            counts.missing += 1;
        }
    }
    Some(counts)
}

fn list(result: Option<(bool, String)>) -> Option<String> {
    let (ok, data) = result?;
    (ok && data.len() <= LIMIT && !data.contains('\u{fffd}')).then_some(data)
}

fn inventory() -> Option<Counts> {
    let apps = list(command(
        FLATPAK,
        &["list", "--app", "--columns=runtime,installation"],
        8,
        LIMIT + 1,
    ))?;
    let runtimes = list(command(
        FLATPAK,
        &["list", "--runtime", "--columns=ref"],
        8,
        LIMIT + 1,
    ))?;
    count(&apps, &runtimes)
}

fn space(path: &Path) -> String {
    fs2::available_space(path)
        .map(|v| (v / (1024 * 1024)).to_string())
        .unwrap_or_else(|_| "unknown".into())
}

fn message_key(n: &Counts) -> &'static str {
    if n.missing > 0 {
        "missing"
    } else if n.system + n.user + n.other == 0 {
        "empty"
    } else {
        "ok"
    }
}

fn totals(n: &Counts) -> String {
    format!(
        "Flatpak system={} user={} other={} runtime-not-listed={}",
        n.system, n.user, n.other, n.missing
    )
}

pub(super) fn report() -> i32 {
    let root = Path::new("/");
    let messages: serde_json::Value = serde_json::from_str(MESSAGES).expect("Flatpak translations");
    let lang = furros_locale::desktop();
    let text = |key: &str| messages[lang][key].as_str().expect("Flatpak message");
    println!(
        "{}",
        boot::summary(root, &std::env::var("XDG_SESSION_TYPE").unwrap_or_default())
    );
    println!("free-MiB root={} home={}", space(root), space(&home()));
    let cmdline = read_value(Path::new("/proc/cmdline"));
    let args: Vec<_> = cmdline.split_ascii_whitespace().collect();
    if boot::medium(root, &args) == "temporary" {
        println!("{}", text("temporary"));
    }
    if matches!(Path::new(FLATPAK).try_exists(), Ok(false)) {
        println!("{}", text("absent"));
        return 0;
    }
    let Some(n) = inventory() else {
        println!("{}", text("unknown"));
        return 1;
    };
    println!("{}\n{}", totals(&n), text(message_key(&n)));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_root_and_persistent_home() {
        let old = "org.furros.Platform/x86_64/stable";
        let new = "org.furros.Next/x86_64/stable";
        let snap = format!("{old}\tsystem\n{new}\tuser\n{old}\tuser\n");
        let regular = format!("{snap}{new}\tsystem\n");
        let all = format!("{old}\n{new}\n");
        let original = count(&regular, &all).unwrap();
        assert_eq!(
            totals(&original),
            "Flatpak system=2 user=2 other=0 runtime-not-listed=0"
        );
        assert_eq!(message_key(&original), "ok");
        let n = count(&snap, old).unwrap();
        assert_eq!(
            totals(&n),
            "Flatpak system=1 user=2 other=0 runtime-not-listed=1"
        );
        assert_eq!(message_key(&n), "missing");
        assert_eq!(count(&regular, &all), Some(original));
    }

    #[test]
    fn match_exact_ref_across_installations_without_revealing_ids() {
        let n = count(
            "org.private.Platform/x86_64/v1\tcustom\norg.private.Platform/i386/v1\tuser\norg.private.Platform/x86_64/v2\tsystem\n",
            "runtime/org.private.Platform/x86_64/v1\n",
        ).unwrap();
        assert_eq!(n.other, 1);
        assert_eq!(n.missing, 2);
        let text = totals(&n);
        for id in ["custom", "org.private", "v1", "i386"] {
            assert!(!text.contains(id));
        }
    }

    #[test]
    fn no_false_success_for_bad_or_incomplete_inventory() {
        for app in [
            "?",
            "x/y/\tuser",
            "bad\tuser",
            "a/b/c\tx\ty",
            "a/b/c\t",
            "x/y/z\tuser\n\n",
        ] {
            assert!(count(app, "").is_none());
        }
        for item in ["x/y", "x/y/z/a", "a/b/c\tx", "a/ /c", "a//b"] {
            assert!(count("", item).is_none());
        }
        assert_eq!(message_key(&count("", "").unwrap()), "empty");
        assert_eq!(count("a/b/c\tuser", "").unwrap().missing, 1);
        assert!(list(None).is_none());
        assert!(list(Some((false, String::new()))).is_none());
        assert!(list(Some((true, "\u{fffd}".into()))).is_none());
        assert!(list(Some((true, "x".repeat(LIMIT + 1)))).is_none());
    }

    #[test]
    fn all_messages_and_boot_modes() {
        let messages: serde_json::Value = serde_json::from_str(MESSAGES).unwrap();
        for lang in furros_locale::SUPPORTED {
            for key in ["temporary", "absent", "unknown", "missing", "ok", "empty"] {
                assert!(!messages[lang][key].as_str().unwrap().trim().is_empty());
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert_ne!(
            boot::medium(root, &["note=systemd.volatile=overlay"]),
            "temporary"
        );
        assert_eq!(
            boot::medium(root, &["systemd.volatile=overlay"]),
            "temporary"
        );
        std::fs::create_dir_all(root.join("run/archiso")).unwrap();
        assert_eq!(boot::medium(root, &["systemd.volatile=overlay"]), "live");
    }
}
