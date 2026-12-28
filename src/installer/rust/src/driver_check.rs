//! Verify all selected kernels before changing early module loading.
mod kernel_modules;

use kernel_modules::{check_kernels, NVIDIA_MODULES};
use std::path::Path;
use std::process::{Command, ExitCode};

fn matches_release(release: &str, vermagic: &str) -> bool {
    vermagic.split_whitespace().next() == Some(release)
}

fn check(kind: &str, kernels: &[&str], modules: &Path) -> Result<bool, &'static str> {
    let required = match kind {
        "nvidia" | "nvidia-dkms" => &NVIDIA_MODULES[..],
        "wl" => &["wl"],
        _ => return Err("unsupported module set"),
    };
    if kernels.is_empty()
        || kernels.iter().any(|k| {
            !matches!(
                *k,
                "linux" | "linux-lts" | "linux-zen" | "linux-furros" | "linux-cachyos"
            )
        })
    {
        return Err("unsupported or missing kernel");
    }
    let mut good = true;
    if kind != "nvidia" {
        let n = check_kernels(modules, required, kernels, |release| {
            eprintln!("Missing DKMS modules for {release} ({kind})");
        })?;
        good &= n == kernels.len();
    }
    let mut found = std::collections::BTreeSet::new();
    for item in std::fs::read_dir(modules).map_err(|_| "missing modules directory")? {
        let dir = item.map_err(|_| "invalid kernel directory")?.path();
        let Ok(pkg) = std::fs::read_to_string(dir.join("pkgbase")) else {
            continue;
        };
        if !kernels.contains(&pkg.trim()) || !dir.join("vmlinuz").is_file() {
            continue;
        }
        let release = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid kernel release")?;
        found.insert(pkg.trim().to_owned());
        if kind != "nvidia" && !dir.join("build/Makefile").is_file() {
            eprintln!("Missing headers for {release} ({}-headers)", pkg.trim());
            good = false;
        }
        for module in required {
            let output = Command::new("/usr/bin/modinfo")
                .args(["-k", release, "-F", "vermagic", module])
                .output()
                .map_err(|_| "modinfo is unavailable")?;
            if !output.status.success()
                || !matches_release(release, &String::from_utf8_lossy(&output.stdout))
            {
                eprintln!("{module}: missing or mismatched module for {release}");
                good = false;
            }
        }
    }
    for k in kernels {
        if !found.contains(*k) {
            eprintln!("No installed kernel image for {k}");
            good = false;
        }
    }
    Ok(good)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some((kind, kernels)) = args.split_first() else {
        return ExitCode::from(2);
    };
    let selected: Vec<_> = kernels.iter().map(String::as_str).collect();
    match check(kind, &selected, Path::new("/usr/lib/modules")) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

#[test]
fn vermagic_is_for_an_exact_release() {
    assert!(matches_release(
        "7.3.6-arch1-2",
        "7.3.6-arch1-2 SMP preempt mod_unload"
    ));
    assert!(!matches_release("7.3.6-arch1-2", "7.3.6-arch1-21 SMP"));
    assert!(!matches_release("7.3.6-arch1-2", ""));
}

#[test]
fn unsupported_input_never_probes_modules() {
    assert!(check("arbitrary", &["linux"], Path::new("/")).is_err());
    assert!(check("wl", &[], Path::new("/")).is_err());
    assert!(check("nvidia", &["--help"], Path::new("/")).is_err());
}
