//! DKMS file checks shared by the installer and the installed diagnostics.
use std::{fs, path::Path};

pub const NVIDIA_MODULES: [&str; 4] = ["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"];
pub(crate) fn complete(dir: &Path, required: &[&str]) -> bool {
    let Ok(items) = fs::read_dir(dir) else {
        return false;
    };
    let mut missing: std::collections::BTreeSet<_> = required.iter().copied().collect();
    for entry in items.flatten() {
        let name = entry.file_name();
        let Some((module, suffix)) = name.to_str().and_then(|s| s.split_once('.')) else {
            continue;
        };
        if matches!(suffix, "ko" | "ko.gz" | "ko.xz" | "ko.zst")
            && entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            missing.remove(module.replace('-', "_").as_str());
        }
    }
    missing.is_empty()
}

pub fn check_kernels(
    modules: &Path,
    required: &[&str],
    kernels: &[&str],
    mut retry: impl FnMut(&str),
) -> Result<usize, &'static str> {
    let mut built = std::collections::BTreeSet::new();
    for dir in fs::read_dir(modules).map_err(|_| "missing kernel modules directory")? {
        let dir = dir.map_err(|_| "invalid kernel directory")?;
        let Ok(pkg) = fs::read_to_string(dir.path().join("pkgbase")) else {
            continue;
        };
        if !kernels.contains(&pkg.trim()) {
            continue;
        }
        let dkms = dir.path().join("updates/dkms");
        if !complete(&dkms, required) {
            let release = dir.file_name();
            retry(release.to_str().ok_or("invalid kernel release")?);
            if !complete(&dkms, required) {
                continue;
            }
        }
        built.insert(pkg.trim().to_owned());
    }
    Ok(built.len())
}
