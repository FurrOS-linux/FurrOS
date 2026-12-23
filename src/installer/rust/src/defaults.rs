//! Fixed system files. The caller cannot supply file names or a destination directory.
use super::{json, Result, Value};

// Desktop I/O limits, rotational BFQ, network defaults, journal and OOM limits.
const DEFAULTS: &[(&str, &str)] = &[
    (
        "etc/sysctl.d/80-furros-desktop.conf",
        concat!(
            "vm.dirty_bytes = 268435456\n",
            "vm.dirty_background_bytes = 67108864\n",
        ),
    ),
    (
        "etc/udev/rules.d/60-furros-ioscheduler.rules",
        "ACTION==\"add|change\", KERNEL==\"sd[a-z]*|mmcblk[0-9]*\", ATTR{queue/rotational}==\"1\", ATTR{queue/scheduler}=\"bfq\"\n",
    ),
    (
        "etc/modprobe.d/80-furros-hardening.conf",
        concat!(
            "install dccp /bin/false\n",
            "install sctp /bin/false\n",
            "install rds /bin/false\n",
            "install tipc /bin/false\n",
        ),
    ),
    (
        "etc/sysctl.d/80-furros-hardening.conf",
        concat!(
            "kernel.kptr_restrict = 2\n",
            "net.ipv4.conf.all.accept_redirects = 0\n",
            "net.ipv4.conf.default.accept_redirects = 0\n",
            "net.ipv6.conf.all.accept_redirects = 0\n",
            "net.ipv6.conf.default.accept_redirects = 0\n",
            "net.ipv4.conf.all.send_redirects = 0\n",
            "net.ipv4.conf.default.send_redirects = 0\n",
            "net.ipv4.conf.all.accept_source_route = 0\n",
            "net.ipv6.conf.all.accept_source_route = 0\n",
        ),
    ),
    (
        "etc/systemd/journald.conf.d/80-furros.conf",
        concat!(
            "[Journal]\n",
            "SystemMaxUse=1G\n",
        ),
    ),
    (
        "etc/systemd/system/user@.service.d/80-furros-oomd.conf",
        concat!(
            "[Service]\n",
            "ManagedOOMMemoryPressure=kill\n",
            "ManagedOOMMemoryPressureLimit=50%\n",
        ),
    ),
    (
        // Both managers report the same cgroup. Keep the PSI settings in sync
        // so a user daemon-reload does not remove it from oomd (systemd #43174).
        "etc/systemd/user/-.slice.d/80-furros-oomd.conf",
        concat!(
            "[Slice]\n",
            "ManagedOOMMemoryPressure=kill\n",
            "ManagedOOMMemoryPressureLimit=50%\n",
        ),
    ),
    (
        "etc/systemd/system/-.slice.d/80-furros-oomd.conf",
        concat!(
            "[Slice]\n",
            "ManagedOOMSwap=kill\n",
        ),
    ),
];

pub(super) fn files(host: &str) -> Result<Vec<(&'static str, String)>> {
    if host.len() > 63
        || !host
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !host.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("invalid hostname");
    }
    let mut files = vec![
        ("etc/hostname", format!("{host}\n")),
        (
            "etc/hosts",
            format!("127.0.0.1 localhost\n::1 localhost\n127.0.1.1 {host}.localdomain {host}\n"),
        ),
    ];
    files.extend(DEFAULTS.iter().map(|&(name, data)| (name, data.to_owned())));
    Ok(files)
}

pub(super) fn write_file(
    root: &std::path::Path,
    name: &str,
    data: &[u8],
    mode: Option<u32>,
) -> std::io::Result<()> {
    use std::{
        fs,
        io::{self, Write},
        path::{Component, Path},
    };
    let relative = Path::new(name);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(io::Error::other("invalid configuration path"));
    }
    let path = root.join(relative);
    let mut dir = root.to_owned();
    for part in relative
        .parent()
        .ok_or_else(|| io::Error::other("missing file name"))?
    {
        dir.push(part);
        match fs::create_dir(&dir) {
            Ok(()) => (),
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists && dir.symlink_metadata()?.is_dir() => {
            }
            Err(e) => return Err(e),
        }
    }
    // Replace a regular file atomically without truncating links to other files.
    let permissions = match path.symlink_metadata() {
        Ok(m) if m.is_file() => Some(m.permissions()),
        Ok(_) => return Err(io::Error::other("unexpected target type")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let tmp = path.with_extension(format!("furros-{}", std::process::id()));
    let mut f = fs::File::create_new(&tmp)?;
    let result = (|| {
        f.write_all(data)?;
        if let Some(mode) = mode {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            #[cfg(not(unix))]
            {
                let mut perms = f.metadata()?.permissions();
                perms.set_readonly(mode & 0o222 == 0);
                f.set_permissions(perms)?;
            }
        } else if let Some(permissions) = permissions {
            f.set_permissions(permissions)?;
        }
        drop(f);
        fs::rename(&tmp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn write_files(root: &std::path::Path, files: &[(&str, String)]) -> std::io::Result<()> {
    for (name, data) in files {
        write_file(root, name, data.as_bytes(), None)?;
    }
    Ok(())
}

pub fn configure(p: &Value) -> Result<Value> {
    if let Some(config) = p.get("system") {
        return super::configure::system(p, config);
    }
    let entries = files(p["hostname"].as_str().ok_or("missing hostname")?)?;
    if !p["dry_run"].as_bool().ok_or("missing execution mode")? {
        #[cfg(target_os = "linux")]
        {
            super::transaction::check_mount(p)?;
            write_files(std::path::Path::new(super::transaction::ROOT), &entries).map_err(|e| {
                eprintln!("{e}");
                "cannot write system configuration"
            })?;
        }
        #[cfg(not(target_os = "linux"))]
        return Err("Linux required");
    }
    Ok(json!(entries.iter().map(|v| v.0).collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_before_writing() {
        for name in ["", "-x", "foo\nbar", "a.b", &"x".repeat(64)] {
            assert!(files(name).is_err());
        }
        assert!(configure(&json!({"hostname":"ok"})).is_err());
        assert_eq!(
            configure(&json!({"hostname":"PC-7","dry_run":true}))
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            10
        );
    }
    #[test]
    fn repeated_configuration() {
        let root = std::env::temp_dir().join(format!("furros-settings-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for h in ["first", "second"] {
            let entries = files(h).unwrap();
            write_files(&root, &entries).unwrap();
            for (file, text) in entries {
                assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), text);
            }
        }
        assert_eq!(
            std::fs::read_to_string(root.join("etc/hostname")).unwrap(),
            "second\n"
        );
        #[cfg(unix)]
        {
            use std::{fs, os::unix::fs::PermissionsExt};
            let executable = root.join("etc/skel/launch");
            let entries = [("etc/skel/launch", "old\n".into())];
            write_files(&root, &entries).unwrap();
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
            write_files(&root, &[("etc/skel/launch", "new\n".into())]).unwrap();
            assert_eq!(
                fs::metadata(&executable).unwrap().permissions().mode() & 0o777,
                0o755
            );
            write_file(&root, "etc/sudoers.d/10-furros", b"fixture", Some(0o440)).unwrap();
            assert_eq!(
                fs::metadata(root.join("etc/sudoers.d/10-furros"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o440
            );
            std::fs::remove_file(root.join("etc/hostname")).unwrap();
            std::os::unix::fs::symlink("hosts", root.join("etc/hostname")).unwrap();
            assert!(write_files(&root, &files("third").unwrap()).is_err());
            assert!(std::fs::read_to_string(root.join("etc/hosts"))
                .unwrap()
                .contains("second.localdomain"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
