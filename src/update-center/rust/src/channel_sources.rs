//! Shared sources for a release change and the standalone 4.7 migration.
pub mod policy;
use crate::{checked, checked_read, err, Result};
use regex::Regex;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::{fs::MetadataExt, io::AsRawFd},
    path::Path,
};
pub const GITHUB: &str = "https://github.com/FurrOS-linux/FurrOS/releases/download/";
pub const OLD: &str =
    "https://github.com/alexmoondev/FurrOS/releases/download/x86_64-beta.4.2-test";
pub const HOSTS: [&str; 3] = ["furros.xyz", "furros.ru", "furros.online"];
pub const ARCH_LIST: &str = "/etc/pacman.d/furros-mirrorlist";
const APT_MIRRORS: &str = "/etc/apt/furros-46.mirrors";
pub const APT_LIST: &str = "/etc/apt/sources.list.d/furros-46.list";
pub const APT_LOCAL: &str = "/etc/apt/sources.list.d/furros-local.list";
const APT_SOURCE:&[u8]=b"deb [signed-by=/usr/share/keyrings/furros-archive-keyring.gpg] mirror+file:/etc/apt/furros-46.mirrors ./\n";
pub const APT_LOCAL_COPY:&str="deb [signed-by=/usr/share/keyrings/furros-archive-keyring.gpg] copy:/var/lib/furros/apt-repo ./";
pub const APT_LOCAL_DIRECT:&str="deb [signed-by=/usr/share/keyrings/furros-archive-keyring.gpg] file:/var/lib/furros/apt-repo ./";
const CHANNEL_LOCK: &str = "/run/furros-release-channel.lock";
pub type Sources = BTreeMap<String, Option<Vec<u8>>>;
pub fn re(p: &str, s: &str) -> bool {
    Regex::new(p).unwrap().is_match(s)
}
pub fn tag(s: &str) -> bool {
    re(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,80}$", s)
}
pub fn official(url: &str, base: &str) -> bool {
    if let Some(t) = url.strip_prefix(GITHUB) {
        return tag(t);
    }
    let suffix = if base == "arch" {
        "x86_64"
    } else {
        "apt/amd64"
    };
    HOSTS.iter().any(|h| {
        re(
            &format!(
                r"^https://{}/repo/(?:[A-Za-z0-9][A-Za-z0-9._-]{{0,80}}/)?{}$",
                regex::escape(h),
                suffix
            ),
            url,
        )
    })
}
pub fn read(p: &str) -> Result<Option<Vec<u8>>> {
    checked_read(Path::new(p))
}
pub fn managed_arch() -> Result<(Vec<String>, Sources)> {
    let Ok(Some(raw)) = read(ARCH_LIST) else {
        return Ok((vec![], Sources::new()));
    };
    let text = String::from_utf8(raw.clone())?;
    let r = Regex::new(r"^Server\s*=\s*(\S+)$")?;
    let mut urls = vec![];
    for row in text.lines() {
        let row = row.split('#').next().unwrap_or("").trim();
        if row.is_empty() {
            continue;
        }
        let Some(c) = r.captures(row) else {
            return Ok((vec![], Sources::new()));
        };
        urls.push(c[1].trim_end_matches('/').to_owned());
    }
    let mut policy = checked(
        &["/usr/bin/pacman-conf", "--repo", "furros", "SigLevel"],
        20,
    )?;
    if policy.is_empty() {
        policy = checked(&["/usr/bin/pacman-conf", "SigLevel"], 20)?
    }
    let required = [
        "PackageRequired",
        "PackageTrustedOnly",
        "DatabaseRequired",
        "DatabaseTrustedOnly",
    ];
    let e = checked(&["/usr/bin/pacman-conf", "--repo", "furros", "Server"], 20)?;
    if urls.is_empty()
        || urls
            != e.lines()
                .map(|u| u.trim_end_matches('/').to_owned())
                .collect::<Vec<_>>()
        || !required
            .iter()
            .all(|r| policy.split_whitespace().any(|p| p == *r))
        || !urls.iter().all(|u| official(u, "arch") || u == OLD)
    {
        return Ok((vec![], Sources::new()));
    }
    Ok((urls, BTreeMap::from([(ARCH_LIST.into(), Some(raw))])))
}
pub fn managed_ubuntu() -> Result<(Vec<String>, Sources)> {
    let (Ok(source), Ok(mirrors), Ok(local)) = (read(APT_LIST), read(APT_MIRRORS), read(APT_LOCAL))
    else {
        return Ok((vec![], Sources::new()));
    };
    let local = String::from_utf8(local.unwrap_or_default())?;
    let known = [APT_LOCAL_COPY, APT_LOCAL_DIRECT].contains(&local.trim());
    let active = source.as_deref().map(policy::marker).transpose()?;
    if active.is_some_and(|(_, s)| s != APT_SOURCE) || source.is_none() && !known {
        return Ok((vec![], Sources::new()));
    }
    let urls = String::from_utf8(mirrors.clone().unwrap_or_default())?
        .lines()
        .map(|s| s.trim_end_matches('/').to_owned())
        .collect::<Vec<_>>();
    if !urls.iter().all(|u| official(u, "ubuntu")) {
        return Ok((vec![], Sources::new()));
    }
    Ok((
        urls,
        BTreeMap::from([(APT_MIRRORS.into(), mirrors), (APT_LIST.into(), source)]),
    ))
}
pub fn source_data(base: &str, urls: &[String]) -> Sources {
    if base == "arch" {
        BTreeMap::from([(
            ARCH_LIST.into(),
            Some(
                urls.iter()
                    .map(|u| format!("Server = {u}\n"))
                    .collect::<String>()
                    .into_bytes(),
            ),
        )])
    } else {
        BTreeMap::from([
            (
                APT_MIRRORS.into(),
                Some(
                    urls.iter()
                        .map(|u| format!("{u}/\n"))
                        .collect::<String>()
                        .into_bytes(),
                ),
            ),
            (APT_LIST.into(), Some(APT_SOURCE.into())),
        ])
    }
}
fn replace(path: &str, before: &Option<Vec<u8>>, after: &Option<Vec<u8>>) -> Result<()> {
    if &read(path)? != before {
        return Err(err(format!("Configuration changed during update: {path}")));
    }
    if before == after {
        return Ok(());
    }
    if let Some(data) = after {
        let p = Path::new(path);
        let parent = p.parent().ok_or_else(|| err("missing parent"))?;
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(data)?;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
        tmp.as_file().sync_all()?;
        if &read(path)? != before {
            return Err(err(format!("Configuration changed during update: {path}")));
        }
        tmp.persist(p)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}
fn sync_source(path: &str, expected: &Option<Vec<u8>>) -> Result<()> {
    if &read(path)? != expected {
        return Err(err(format!(
            "Could not verify source configuration: {path}"
        )));
    }
    fs::File::open(Path::new(path).parent().unwrap())?.sync_all()?;
    Ok(())
}
pub fn activate(before: &Sources, after: &Sources) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o644)
        .open(CHANNEL_LOCK)?;
    let info = lock.metadata()?;
    if !info.is_file()
        || info.uid() != 0
        || info.nlink() != 1
        || info.len() != 0
        || info.mode() & 0o022 != 0
    {
        return Err(err("Unsafe channel lock"));
    }
    let stdin = fs::metadata("/proc/self/fd/0");
    let fd = if stdin.is_ok_and(|m| m.ino() == info.ino() && m.dev() == info.dev()) {
        0
    } else {
        lock.as_raw_fd()
    };
    if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(err("Another update or channel change is in progress."));
    }
    let mut done: Vec<String> = vec![];
    let result = (|| -> Result<()> {
        for (p, v) in before {
            if &read(p)? != v {
                return Err(err("Source configuration changed during verification."));
            }
        }
        if after.contains_key(APT_LIST) && managed_ubuntu()?.1 != *before {
            return Err(err("APT source configuration changed during verification."));
        }
        if after.contains_key(ARCH_LIST) && managed_arch()?.1 != *before {
            return Err(err(
                "Pacman source configuration changed during verification.",
            ));
        }
        let mut paths: Vec<_> = after.keys().collect();
        paths.sort_by_key(|p| if p.as_str() == APT_LIST { 1 } else { 0 });
        for p in paths {
            let data = &after[p];
            if &before[p] != data {
                replace(p, &before[p], data)?;
                done.push(p.clone());
                sync_source(p, data)?
            }
        }
        if after.contains_key(ARCH_LIST) {
            let base = checked(&["/usr/bin/pacman-conf", "DBPath"], 20)?;
            let db = Path::new(if base.is_empty() {
                "/var/lib/pacman"
            } else {
                &base
            })
            .join("sync");
            for n in [
                "furros.db",
                "furros.db.sig",
                "furros.files",
                "furros.files.sig",
            ] {
                let p = db.join(n);
                if fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                    use std::ffi::CString;
                    use std::os::unix::ffi::OsStrExt;
                    let path = CString::new(p.as_os_str().as_bytes())?;
                    let times = [libc::timespec {
                        tv_sec: 1,
                        tv_nsec: 0,
                    }; 2];
                    if unsafe {
                        libc::utimensat(
                            libc::AT_FDCWD,
                            path.as_ptr(),
                            times.as_ptr(),
                            libc::AT_SYMLINK_NOFOLLOW,
                        )
                    } != 0
                    {
                        return Err(std::io::Error::last_os_error().into());
                    }
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut unrecovered = vec![];
        for p in done.iter().rev() {
            if replace(p, &after[p], &before[p])
                .and_then(|_| sync_source(p, &before[p]))
                .is_err()
            {
                unrecovered.push(p.clone());
                if p == APT_LIST && before[p].is_none() {
                    break;
                }
            }
        }
        if !unrecovered.is_empty() {
            return Err(err(format!(
                "Could not restore source configuration: {}",
                unrecovered.join(", ")
            )));
        }
        return Err(e);
    }
    Ok(())
}
