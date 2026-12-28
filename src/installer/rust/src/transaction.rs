//! Install only the local pacman transaction that passed preflight. The process
//! becomes pacstrap so its output, exit code and signals reach the same caller.
use super::{json, strings, Result, Value};
use std::path::Path;

pub(super) const ROOT: &str = "/mnt/furros";

pub(super) fn package_args(p: &Value) -> Result<Vec<&str>> {
    let config = p["config"]
        .as_str()
        .ok_or("missing package configuration")?;
    let path = Path::new(config);
    if !config.starts_with('/')
        || path.file_name().and_then(|n| n.to_str()) != Some("pacman-local.conf")
    {
        return Err("invalid package configuration path");
    }
    let packages = strings(&p["packages"])?;
    if packages.is_empty()
        || packages.iter().any(|name| {
            name.is_empty()
                || name.starts_with('-')
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.+@:=<>".contains(&b))
        })
    {
        return Err("invalid package target");
    }
    let mut args = vec!["-oL", "/usr/bin/pacstrap", "-K", "-c", "-C", config, ROOT];
    args.extend(packages);
    Ok(args)
}

#[cfg(target_os = "linux")]
pub(super) fn checked_args(p: &Value) -> Result<Vec<&str>> {
    use std::os::unix::fs::MetadataExt;
    let args = package_args(p)?;
    let config = Path::new(args[5]);
    for path in [config, config.parent().ok_or("missing package directory")?] {
        let meta = path
            .symlink_metadata()
            .map_err(|_| "missing local package configuration")?;
        if meta.uid() != 0
            || meta.mode() & 0o022 != 0
            || meta.is_symlink()
            || (path == config && !meta.is_file())
        {
            return Err("untrusted package configuration");
        }
    }
    check_mount(p)?;
    Ok(args)
}
#[cfg(not(target_os = "linux"))]
pub(super) fn checked_args(_: &Value) -> Result<Vec<&str>> {
    Err("Linux required")
}
#[cfg(target_os = "linux")]
pub fn install(p: &Value) -> Result<Value> {
    use std::os::unix::process::CommandExt;
    use std::process::Command;
    let args = checked_args(p)?;
    let error = Command::new("/usr/bin/stdbuf")
        .args(args)
        .env("LC_ALL", "C")
        .exec();
    eprintln!("{error}");
    Err("cannot launch pacstrap")
}

#[cfg(target_os = "linux")]
pub(super) fn check_device_mount(path: &Path, expected: Option<&str>) -> Result<()> {
    use std::{os::unix::fs::FileTypeExt, process::Command};
    let raw = Command::new("/usr/bin/findmnt")
        .args(["-nro", "SOURCE", "--mountpoint"])
        .arg(path)
        .env("LC_ALL", "C")
        .output()
        .map_err(|_| "cannot inspect installation mount")?;
    let source = std::str::from_utf8(&raw.stdout)
        .map_err(|_| "invalid mount source")?
        .trim();
    match expected {
        None if raw.status.code() == Some(1) && source.is_empty() && raw.stderr.is_empty() => {
            Ok(())
        }
        None => Err("unexpected mount in the installation"),
        Some(_) if !raw.status.success() || source.is_empty() || source.lines().count() != 1 => {
            Err("installation device is not mounted")
        }
        Some(target) => {
            let actual = Path::new(source.split('[').next().ok_or("missing source")?)
                .canonicalize()
                .map_err(|_| "mount source unavailable")?;
            let device = Path::new(target)
                .canonicalize()
                .map_err(|_| "installation device unavailable")?;
            if !device.starts_with("/dev")
                || device != actual
                || !device
                    .metadata()
                    .is_ok_and(|m| m.file_type().is_block_device())
            {
                return Err("installation mount changed");
            }
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn check_mount(p: &Value) -> Result<()> {
    let target = p["target"].as_str().ok_or("missing target")?;
    check_device_mount(Path::new(ROOT), Some(target))
}

#[cfg(not(target_os = "linux"))]
pub fn install(p: &Value) -> Result<Value> {
    package_args(p)?;
    Err("Linux required")
}

fn audit(root: &Path, p: &Value) -> Result<Value> {
    let kernel = p["kernel"].as_str().ok_or("missing kernel")?;
    if !crate::kernels::ALL.contains(&kernel) {
        return Err("unexpected kernel");
    }
    let mut paths = vec!["etc/fstab".to_owned(), "etc/kernel/cmdline".to_owned()];
    if p["grub"] == true {
        paths.push("boot/grub/grub.cfg".to_string());
    }
    for k in crate::kernels::ALL {
        paths.extend([
            format!("boot/vmlinuz-{k}"),
            format!("boot/initramfs-{k}.img"),
        ]);
    }
    let missing: Vec<_> = paths
        .into_iter()
        .filter(|s| {
            !root
                .join(s)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        })
        .collect();
    Ok(json!(missing))
}

pub fn verify(p: &Value) -> Result<Value> {
    audit(Path::new(ROOT), p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_transaction() {
        let mut p =
            json!({"config":"/tmp/test/pacman-local.conf","packages":["base","linux","qt6-base"]});
        let args = package_args(&p).unwrap();
        assert_eq!(&args[6..], &[ROOT, "base", "linux", "qt6-base"]);
        p["packages"] = json!(["--root"]);
        assert!(package_args(&p).is_err());
    }
    #[test]
    fn secondary_kernel() {
        let dir = std::env::temp_dir().join(format!("furros-target-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let p = json!({"kernel":"linux-lts","grub":true});
        let r = audit(&dir, &p).unwrap();
        assert!(r.as_array().unwrap().contains(&json!("boot/vmlinuz-linux")));
        assert!(r
            .as_array()
            .unwrap()
            .contains(&json!("boot/initramfs-linux-lts.img")));
        assert!(r.as_array().unwrap().contains(&json!("boot/grub/grub.cfg")));
        for kernel in crate::kernels::ALL {
            for path in [
                format!("boot/vmlinuz-{kernel}"),
                format!("boot/initramfs-{kernel}.img"),
            ] {
                assert!(r.as_array().unwrap().contains(&json!(path)));
            }
        }
        assert!(audit(&dir, &json!({"kernel":"linux-other"})).is_err());
        std::fs::remove_dir(dir).unwrap();
    }
}
