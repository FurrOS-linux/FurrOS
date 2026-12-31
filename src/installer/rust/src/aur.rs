//! Build only the pinned catalog revisions, under a disposable account with
//! no sudo permissions. Network retries never repeat a package installation.
use crate::{
    bootstrap::capture,
    extras::{selected, Questions},
    strings,
    transaction::ROOT,
    Result, Value,
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

fn chroot(args: &[&str]) -> Result<()> {
    capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat()).map(|_| ())
}
fn transient(reason: &str) -> bool {
    let s = reason.to_ascii_lowercase();
    if ["validity check", "checksum", "signature", "integrity"]
        .iter()
        .any(|needle| s.contains(needle))
    {
        return false;
    }
    [
        "could not resolve",
        "couldn't resolve",
        "timed out",
        "timeout",
        "connection reset",
        "failed to connect",
        "couldn't connect",
        "early eof",
        "http 5",
        "error: 5",
        "network is unreachable",
        "transfer closed",
        "curl: (18)",
        "curl: (28)",
        "curl: (56)",
        "tls connection",
    ]
    .iter()
    .any(|needle| s.contains(needle))
}
fn download(args: &[&str]) -> Result<()> {
    retry(
        || {
            let result = Command::new("/usr/bin/arch-chroot")
                .arg(ROOT)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .map_err(|_| "cannot start AUR download")?;
            if result.status.success() {
                return Ok(None);
            }
            let error = String::from_utf8_lossy(&result.stderr);
            eprintln!("{error}");
            Ok(Some(error.into_owned()))
        },
        std::thread::sleep,
    )
}
fn retry(
    mut attempt: impl FnMut() -> Result<Option<String>>,
    mut wait: impl FnMut(Duration),
) -> Result<()> {
    for i in 1..=3 {
        let Some(reason) = attempt()? else {
            return Ok(());
        };
        if !transient(&reason) || i == 3 {
            break;
        }
        wait(Duration::from_secs(1 << i));
    }
    Err("AUR download or source verification failed")
}
fn build(bundle: &Value, user: &str) -> Result<()> {
    let list = strings(&bundle["aur"])?;
    let [name, commit, version] = list[..] else {
        return Err("invalid AUR catalog record");
    };
    if commit.len() != 40
        || !commit.bytes().all(|c| c.is_ascii_hexdigit())
        || [name, version].iter().any(|s| {
            s.is_empty()
                || s.starts_with(['-', '.'])
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
        })
    {
        return Err("invalid pinned revision");
    }
    let home = format!("/var/tmp/{user}");
    let folder = format!("{home}/{name}");
    let env = format!("HOME={home}");
    let prefix = &[
        "timeout",
        "--kill-after=10s",
        "900s",
        "runuser",
        "-u",
        user,
        "--",
        "env",
        "LC_ALL=C",
        "GIT_TERMINAL_PROMPT=0",
        &env,
    ][..];
    chroot(&[prefix, &["git", "init", "-q", &folder]].concat())?;
    let git = [prefix, &["git", "-C", &folder]].concat();
    download(
        &[
            git.as_slice(),
            &[
                "fetch",
                "--no-tags",
                &format!("https://aur.archlinux.org/{name}.git"),
                "HEAD",
            ],
        ]
        .concat(),
    )?;
    chroot(&[git.as_slice(), &["checkout", "--detach", commit]].concat())?;
    let make = [
        prefix,
        &[
            "bash",
            "-c",
            r#"cd "$1" && shift && exec makepkg "$@""#,
            "build",
            &folder,
        ],
    ]
    .concat();
    download(&[make.as_slice(), &["--verifysource", "--noconfirm"]].concat())?;
    chroot(&[make.as_slice(), &["--noconfirm", "--nocheck"]].concat())?;
    let archive = format!("{folder}/{name}-{version}-x86_64.pkg.tar.zst");
    let path = Path::new(ROOT).join(&archive[1..]);
    if !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || !path.canonicalize().is_ok_and(|p| p == path)
    {
        return Err("invalid AUR build output");
    }
    chroot(&["pacman", "-U", "--noconfirm", "--needed", &archive])?;
    chroot(&["pacman", "-Q", name])?;
    chroot(&[
        "test",
        "-x",
        bundle["executable"].as_str().ok_or("missing executable")?,
    ])
}
fn temporary(bundle: &Value) -> Result<()> {
    let seed =
        fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|_| "missing kernel RNG")?;
    let suffix: String = seed
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(12)
        .collect();
    if suffix.len() != 12 {
        return Err("invalid temporary username");
    }
    with_account(&format!("furbuild-{suffix}"), chroot, |user| {
        build(bundle, user)
    })
}
fn with_account(
    user: &str,
    mut command: impl FnMut(&[&str]) -> Result<()>,
    compile: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    command(&[
        "useradd",
        "--system",
        "--create-home",
        "--home-dir",
        &format!("/var/tmp/{user}"),
        "--shell",
        "/usr/bin/nologin",
        user,
    ])?;
    let result = compile(user);
    command(&["userdel", "-r", user]).map_err(|_| "cannot remove temporary build user")?;
    result
}
fn service() -> Result<()> {
    let file = Path::new(ROOT).join("opt/zapret2/config");
    enable_service(&file, chroot)
}
fn enable_service(file: &Path, mut command: impl FnMut(&[&str]) -> Result<()>) -> Result<()> {
    let original = fs::read_to_string(file).map_err(|_| "missing service configuration")?;
    if original.lines().any(|line| line == "NFQWS2_ENABLE=0") {
        let updated = original
            .lines()
            .map(|line| {
                if line == "NFQWS2_ENABLE=0" {
                    "NFQWS2_ENABLE=1"
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(file, updated).map_err(|_| "cannot write service configuration")?;
    } else if !original.lines().any(|line| line == "NFQWS2_ENABLE=1") {
        return Err("invalid service configuration");
    }
    command(&["systemctl", "enable", "zapret2.service"])?;
    command(&["systemctl", "is-enabled", "zapret2.service"])
}
pub fn install(p: &mut Value, ask: &mut Questions, out: &mut impl Write) -> Result<()> {
    install_with(p, ask, out, temporary, service)
}
fn install_with(
    p: &mut Value,
    ask: &mut Questions,
    out: &mut impl Write,
    mut temporary: impl FnMut(&Value) -> Result<()>,
    service: impl Fn() -> Result<()>,
) -> Result<()> {
    for row in selected(p, "apps")?
        .into_iter()
        .filter(|row| row["aur"].is_array())
    {
        let name = row["aur"][0].as_str().ok_or("missing AUR package")?;
        let _ = writeln!(out, "@@P 88.0 AUR · {name}");
        match temporary(row) {
            Err(e @ "cannot remove temporary build user") => return Err(e),
            Err(e) => {
                ask.skip(out, name, e)?;
                p["apps"]
                    .as_array_mut()
                    .ok_or("invalid app selection")?
                    .retain(|id| id != &row["id"]);
            }
            Ok(()) if row["id"] == "bypass-zapret2" => {
                if let Err(e) = service() {
                    let _ = writeln!(out, "@@W Zapret2: {e}");
                }
            }
            _ => (),
        }
    }
    Ok(())
}
#[test]
fn retry_network_failures_only() {
    assert!(transient("fatal: early EOF"));
    assert!(!transient("signature verification failed after timeout"));
    assert!(!transient("package conflict"));
}

#[test]
fn retry_count_and_delays() {
    let mut attempts = 0;
    let mut waits = Vec::new();
    retry(
        || {
            attempts += 1;
            Ok((attempts == 1).then(|| "curl: (28) timed out".to_string()))
        },
        |d| waits.push(d.as_secs()),
    )
    .unwrap();
    assert_eq!((attempts, waits), (2, vec![2]));
    for (error, limit) in [("invalid checksum", 1), ("early EOF", 3)] {
        let mut n = 0;
        assert!(retry(
            || {
                n += 1;
                Ok(Some(error.into()))
            },
            |_| {}
        )
        .is_err());
        assert_eq!(n, limit);
    }
}
#[test]
fn optional_build_cleanup() {
    use crate::json;
    let mut plan = json!({"apps":[]});
    let mut ask = Questions {
        interactive: false,
        input: &mut std::io::empty(),
    };
    let mut report = Vec::new();
    install_with(&mut plan, &mut ask, &mut report, |_| panic!(), || panic!()).unwrap();
    plan["apps"] = json!(["bypass-zapret2", "bypass-tgwsproxy"]);
    let mut commands = Vec::new();
    install_with(
        &mut plan,
        &mut ask,
        &mut report,
        |row| {
            let id = row["id"].as_str().unwrap();
            with_account(
                id,
                |a| {
                    commands.push((a[0].to_owned(), a.last().unwrap().to_string()));
                    Ok(())
                },
                |_| {
                    if id == "bypass-zapret2" {
                        Err("offline")
                    } else {
                        Ok(())
                    }
                },
            )
        },
        || panic!(),
    )
    .unwrap();
    assert_eq!(plan["apps"], json!(["bypass-tgwsproxy"]));
    assert_eq!(commands.len(), 4);
    for pair in commands.as_chunks::<2>().0 {
        assert_eq!(pair[0].0, "useradd");
        assert_eq!(pair[1].0, "userdel");
        assert_eq!(pair[0].1, pair[1].1);
    }
    assert_eq!(
        with_account(
            "fixture",
            |a| if a[0] == "userdel" {
                Err("busy")
            } else {
                Ok(())
            },
            |_| Err("offline")
        ),
        Err("cannot remove temporary build user")
    );
}
#[test]
fn service_failure_is_reported() {
    let dir = std::env::temp_dir().join(format!("furros-service-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config");
    fs::write(&file, "# defaults\nNFQWS2_ENABLE=0\n").unwrap();
    assert_eq!(
        enable_service(&file, |_| Err("service failed")),
        Err("service failed")
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# defaults\nNFQWS2_ENABLE=1\n"
    );
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}
