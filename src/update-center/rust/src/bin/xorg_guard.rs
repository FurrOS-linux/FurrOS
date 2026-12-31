use furros_update_tools::{checked, err, Result};
use regex::Regex;
use std::{collections::HashSet, io::Read};
const SERVER: &str = "xorg-server";
const DRIVER: &str = "nvidia-580xx-utils";
fn query(args: &[&str]) -> Result<String> {
    let mut a = vec!["/usr/bin/pacman"];
    a.extend_from_slice(args);
    checked(&a, 30)
}
fn package(name: &str, installing: bool) -> Result<(String, String)> {
    let data = if installing {
        query(&["-Sp", "--print-format", "%n %v %P", "--noconfirm", name])?
    } else {
        query(&["-Qi", name])?
    };
    if installing {
        for row in data.lines() {
            let mut f = row.split_whitespace();
            if f.next() == Some(name) {
                if let Some(v) = f.next() {
                    return Ok((v.into(), row.into()));
                }
            }
        }
    } else if let Some(c) = Regex::new(r"(?m)^Version\s*:\s*(\S+)")?.captures(&data) {
        return Ok((c[1].into(), data.clone()));
    }
    Err(err(format!(
        "Cannot determine the selected version of {name}."
    )))
}
#[path = "../../../../xorg_compat.rs"]
mod xorg_compat;
use xorg_compat::{policy, video_abi, Policy};

fn abi(info: &str) -> Result<u32> {
    video_abi(info).ok_or_else(|| err("Missing Xorg video driver ABI."))
}
fn classify(version: &str, major: u32) -> Result<Policy> {
    policy(version, major).ok_or_else(|| err("Cannot determine NVIDIA 580xx package version."))
}
fn installed_policy() -> Result<Policy> {
    classify(&package(DRIVER, false)?.0, abi(&package(SERVER, false)?.1)?)
}
// Don't prevent owners of an already mismatched pair from applying repairs.
// An untested pair may be working, so never replace it with a known failure.
fn may_repair(current: Policy, next: Policy) -> bool {
    current == Policy::Incompatible || (current == Policy::Unverified && next == Policy::Unverified)
}
fn installed() -> Result<HashSet<String>> {
    Ok(query(&["-Qq"])?.lines().map(str::to_owned).collect())
}
fn transaction(input: &str) -> Result<()> {
    let changes: HashSet<&str> = input
        .lines()
        .filter(|x| *x == SERVER || *x == DRIVER)
        .collect();
    if changes.is_empty() {
        return Ok(());
    }
    let i = installed()?;
    if ![SERVER, DRIVER]
        .iter()
        .all(|n| i.contains(*n) || changes.contains(*n))
    {
        return Ok(());
    }
    let driver = package(DRIVER, changes.contains(DRIVER))?.0;
    let (server, meta) = package(SERVER, changes.contains(SERVER))?;
    let major = abi(&meta)?;
    let next = classify(&driver, major)?;
    let reason = match next {
        Policy::Allow => return Ok(()),
        Policy::Incompatible => "is incompatible with",
        Policy::Unverified => "has not been verified with",
    };
    let message = format!("Xorg {server} (video ABI {major}) {reason} NVIDIA {driver}. The X11 login screen may fail. Check furros-drivers --display-report.");
    if i.contains(DRIVER) && i.contains(SERVER) && may_repair(installed_policy()?, next) {
        eprintln!("{message}");
        return Ok(());
    }
    Err(err(format!("{message} Upgrade stopped before replacing packages. Use a compatible driver and Xorg together.")))
}
fn execute() -> Result<()> {
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [a] if a == "--hook-dirs" => {
            let exe = std::env::current_exe()?;
            let here = exe.parent().ok_or_else(|| err("missing hook directory"))?;
            if !here.join("03-furros-xorg.hook").is_file() {
                return Err(err("Missing FurrOS Xorg transaction hook."));
            }
            let paths = checked(&["/usr/bin/pacman-conf", "HookDir"], 10)?;
            if paths
                .lines()
                .map(|p| p.trim_end_matches('/'))
                .collect::<Vec<_>>()
                == ["/etc/pacman.d/hooks"]
            {
                println!("--hookdir=/etc/pacman.d/hooks")
            }
            println!("--hookdir={}", here.display());
        }
        [a] if a == "--check-x11" => {
            let i = installed()?;
            if i.contains(DRIVER) && i.contains(SERVER) {
                let d = package(DRIVER, false)?.0;
                let (s, m) = package(SERVER, false)?;
                let status = classify(&d, abi(&m)?)?;
                if status == Policy::Unverified {
                    return Err(err(format!(
                        "Xorg {s} has not been verified with NVIDIA {d}. Check furros-drivers --display-report before starting X11."
                    )));
                }
                if status == Policy::Incompatible {
                    let mut hint =
                        "Check furros-drivers --display-report before starting X11.".to_owned();
                    if s == "26.1.0-4" && d == "580.196.11-1" {
                        hint.push_str(
                            " To check recovery options run furros-drivers --repair-x11 --check.",
                        )
                    }
                    return Err(err(format!(
                        "Xorg {s} is incompatible with NVIDIA {d}. {hint}"
                    )));
                }
            }
        }
        [a] if a == "--transaction" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            transaction(&text)?;
        }
        [a] if a == "--aur" => {
            if installed()?.contains(SERVER) {
                for v in [false, true] {
                    if xorg_compat::unverified_family(abi(&package(SERVER, v)?.1)?) {
                        return Err(err("Check NVIDIA 580xx compatibility with Xorg ABI 28 before installing from the AUR."));
                    }
                }
            }
        }
        _ => {
            return Err(err(
                "Expected --transaction, --check-x11, --aur or --hook-dirs.",
            ))
        }
    }
    Ok(())
}
fn main() {
    furros_update_tools::show_version!();
    if let Err(e) = execute() {
        eprintln!("FurrOS Xorg: {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries() {
        assert!(may_repair(Policy::Incompatible, Policy::Unverified));
        assert!(may_repair(Policy::Incompatible, Policy::Incompatible));
        assert!(may_repair(Policy::Unverified, Policy::Unverified));
        assert!(!may_repair(Policy::Unverified, Policy::Incompatible));
        assert!(!may_repair(Policy::Allow, Policy::Unverified));
        assert_eq!(abi("Provides: X-ABI-VIDEODRV_VERSION=28.1").unwrap(), 28);
        assert!(classify("bogus", 28).is_err());
    }
}
