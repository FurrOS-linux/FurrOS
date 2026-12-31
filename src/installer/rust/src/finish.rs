//! Enable the signed repository only after every package transaction is complete.
use crate::{
    bootstrap::{capture, Base, Scratch},
    defaults, json, signed,
    transaction::{self, ROOT},
    Result, Value,
};
use std::{fs, io::Write, path::Path};

pub(super) fn mirrorlist(input: &str, version: &str) -> Result<String> {
    if version.len() > 63
        || !version.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("invalid repository version");
    }
    let mut urls = Vec::new();
    for line in input
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let raw = line
            .split_once('=')
            .filter(|(k, _)| k.trim() == "Server")
            .ok_or("invalid mirror directive")?
            .1
            .trim()
            .trim_end_matches('/');
        let rest = raw
            .strip_prefix("https://")
            .ok_or("expected HTTPS mirror")?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let domain = if let Some((name, port)) = host.split_once(':') {
            if port.parse::<u16>().is_err() {
                return Err("invalid mirror port");
            }
            name
        } else {
            host
        };
        let lower = domain.trim_end_matches('.').to_ascii_lowercase();
        if lower.is_empty()
            || lower == "invalid"
            || lower.ends_with(".invalid")
            || !domain
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        {
            return Err("invalid mirror URL");
        }
        let url = if matches!(host, "furros.xyz" | "furros.online" | "furros.ru")
            && path == "repo/x86_64"
        {
            format!("https://{host}/repo/{version}/x86_64")
        } else {
            raw.to_owned()
        };
        if !urls.contains(&url) {
            urls.push(url)
        }
    }
    if urls.is_empty() {
        return Err("no usable project mirrors");
    }
    if matches!(version, "1.0-beta.4.5" | "1.0-beta.4.6" | "1.0-beta.4.7")
        && ["furros.xyz", "furros.ru", "furros.online"]
            .iter()
            .any(|host| urls.contains(&format!("https://{host}/repo/{version}/x86_64")))
    {
        let tag = if version == "1.0-beta.4.7" {
            "v1.0-beta.4.7"
        } else if version == "1.0-beta.4.6" {
            include_str!("../../../../tools/migration/preview-tag").trim()
        } else {
            "v1.0-beta.4.5"
        };
        let backup = format!("https://github.com/FurrOS-linux/FurrOS/releases/download/{tag}");
        if !urls.contains(&backup) {
            urls.push(backup);
        }
    }
    Ok(urls
        .into_iter()
        .map(|u| format!("Server = {u}\n"))
        .collect())
}
fn seed(root: &Path) -> Result<()> {
    seed_verified(root, Path::new(signed::REPO), |file| {
        signed::Trust::new()?.verify(file)
    })
}
fn seed_verified(root: &Path, repo: &Path, verify: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let sync = root.join("var/lib/pacman/sync");
    fs::create_dir_all(&sync).map_err(|_| "cannot create pacman sync directory")?;
    let files = ["furros.db.sig", "furros.db"];
    if files
        .iter()
        .any(|name| sync.join(name).symlink_metadata().is_ok())
    {
        return Ok(());
    }
    let tmp = Scratch::new(&sync)?;
    for name in files {
        fs::copy(repo.join(name), tmp.0.join(name))
            .map_err(|_| "cannot stage repository database")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(tmp.0.join(name), fs::Permissions::from_mode(0o644))
                .map_err(|_| "cannot set database permissions")?;
        }
    }
    verify(&tmp.0.join("furros.db"))?;
    for name in files {
        fs::hard_link(tmp.0.join(name), sync.join(name))
            .map_err(|_| "cannot publish verified repository")?;
    }
    Ok(())
}
fn repository_version(share: &Path) -> String {
    fs::read_to_string(share.join(if share.join("repository-version").is_file() {
        "repository-version"
    } else {
        "build-version"
    }))
    .unwrap_or_default()
}
fn enable(root: &Path, report: &mut impl Write) -> Result<()> {
    let file = "etc/pacman.d/furros-mirrorlist";
    let current = fs::read_to_string(root.join(file)).unwrap_or_default();
    // This exact marker is shipped by build_repo.sh for a local test image.
    // A missing file, an arbitrary comment or a broken URL is still an error.
    if current.trim() == "# Packages were installed from the signed ISO repository." {
        let _ = writeln!(report, "@@W This ISO has no FurrOS update channel.");
        return Ok(());
    }
    let version = repository_version(Path::new("/usr/share/furros"));
    let Ok(updated) = mirrorlist(&current, version.trim()) else {
        let _ = writeln!(
            report,
            "@@W No online FurrOS repository enabled. Check the project mirrors."
        );
        return Ok(());
    };
    if updated != current {
        defaults::write_file(root, file, updated.as_bytes(), None)
            .map_err(|_| "cannot pin repository mirrors")?
    }
    seed(root)?;
    let path = "etc/pacman.conf";
    let mut conf = fs::read_to_string(root.join(path))
        .map_err(|_| "cannot read installed pacman configuration")?;
    if !conf.lines().any(|s| s.trim() == "[furros]") {
        conf += "\n[furros]\nSigLevel = Required\nInclude = /etc/pacman.d/furros-mirrorlist\n";
        defaults::write_file(root, path, conf.as_bytes(), None)
            .map_err(|_| "cannot enable signed repository")?;
    }
    Ok(())
}
pub fn audit(
    plan: &Value,
    base: &Base,
    grub: bool,
    devices: &Value,
    report: &mut impl Write,
) -> Result<()> {
    #[cfg(target_os = "linux")]
    transaction::check_mount(devices)?;
    #[cfg(not(target_os = "linux"))]
    let _ = devices;
    let _ = writeln!(
        report,
        "@@S finish\n@@P 98.0 {}",
        if plan["ui_lang"] == "en" {
            "Checking installed system"
        } else {
            "Проверяю установленную систему"
        }
    );
    crate::bootstrap::verify(&base.targets, &base.groups)?;
    capture("/usr/bin/arch-chroot", &[ROOT, "pacman", "-Dk"])?;
    let missing = transaction::verify(
        &json!({"kernel":plan["kernel"].as_str().unwrap_or("linux"),"grub":grub}),
    )?;
    if missing != json!([]) {
        eprintln!("Missing files: {missing}");
        return Err("installed system incomplete");
    }
    let root = Path::new(ROOT);
    enable(root, report)?;
    match fs::remove_file(root.join("etc/sudoers.d/99-furros-install")) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("failed to remove temporary installer privileges"),
    }
    capture("/usr/bin/sync", &[])?;
    Ok(())
}
#[test]
fn pin_only_project_urls() {
    let config="Server = https://furros.xyz/repo/x86_64/\nServer = https://example.org/repo\nServer = https://example.org/repo\n";
    assert_eq!(
        mirrorlist(config, "beta.4").unwrap(),
        "Server = https://furros.xyz/repo/beta.4/x86_64\nServer = https://example.org/repo\n"
    );
    for bad in [
        "Server = http://furros.xyz",
        "Server = https://example.invalid",
        "SigLevel = Never",
        "Server = https://x@y",
    ] {
        assert!(mirrorlist(bad, "beta.4").is_err());
    }
    assert!(mirrorlist(config, "../bad").is_err());
}

#[test]
fn snapshot_is_independent_of_preview() {
    let share = std::env::temp_dir().join(format!("furros-version-{}", std::process::id()));
    fs::create_dir(&share).unwrap();
    fs::write(share.join("build-version"), "1.0-beta.4.5").unwrap();
    assert_eq!(repository_version(&share), "1.0-beta.4.5");
    fs::write(share.join("repository-version"), "1.0-beta.4.3.2").unwrap();
    assert_eq!(repository_version(&share), "1.0-beta.4.3.2");
    for name in ["build-version", "repository-version"] {
        fs::remove_file(share.join(name)).unwrap();
    }
    fs::remove_dir(share).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn local_iso_notice_is_distinct_from_missing_or_broken_mirrors() {
    let dir = Scratch::new(Path::new("/tmp")).unwrap();
    let root = &dir.0;
    let mirror = root.join("etc/pacman.d/furros-mirrorlist");
    fs::create_dir_all(mirror.parent().unwrap()).unwrap();
    let conf = root.join("etc/pacman.conf");
    fs::write(&conf, "[core]\n[extra]\n").unwrap();
    let marker = "# Packages were installed from the signed ISO repository.\n";
    let local = "@@W This ISO has no FurrOS update channel.\n";
    let broken = "@@W No online FurrOS repository enabled. Check the project mirrors.\n";
    for (input, message) in [
        (None, broken),
        (Some(""), broken),
        (Some("# empty"), broken),
        (Some("Server = http://example.invalid"), broken),
        (Some(marker), local),
    ] {
        if let Some(text) = input {
            fs::write(&mirror, text).unwrap();
        }
        let mut report = vec![];
        enable(root, &mut report).unwrap();
        assert_eq!(report, message.as_bytes());
        assert_eq!(fs::read_to_string(&conf).unwrap(), "[core]\n[extra]\n");
        assert!(!root.join("var/lib/pacman/sync").exists());
    }
    let public = format!("{marker}Server = https://furros.xyz/repo/1.0-beta5/x86_64\n");
    assert_eq!(
        mirrorlist(&public, "1.0-beta5").unwrap(),
        "Server = https://furros.xyz/repo/1.0-beta5/x86_64\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn invalid_index_never_reaches_pacman() {
    let dir = Scratch::new(Path::new("/tmp")).unwrap();
    let root = &dir.0;
    for name in ["furros.db", "furros.db.sig"] {
        fs::write(root.join(name), "fixture").unwrap();
    }
    assert_eq!(
        seed_verified(root, root, |_| Err("bad signature")),
        Err("bad signature")
    );
    let sync = root.join("var/lib/pacman/sync");
    assert_eq!(fs::read_dir(&sync).unwrap().count(), 0);
    seed_verified(root, root, |_| Ok(())).unwrap();
    assert_eq!(fs::read_dir(&sync).unwrap().count(), 2);
}

#[test]
fn rc_uses_versioned_mirrors_only() {
    let v = "1.0-beta.4.7-rc2";
    let config = "Server = https://furros.ru/repo/x86_64";
    let result = mirrorlist(config, v).unwrap();
    assert_eq!(
        result,
        format!("Server = https://furros.ru/repo/{v}/x86_64\n")
    );
    assert_eq!(mirrorlist(&result, v).unwrap(), result);
}

#[test]
fn signed_backup_is_last_and_only_for_supported_project_mirrors() {
    let config = "Server = https://furros.ru/repo/x86_64";
    for v in ["1.0-beta.4.5", "1.0-beta.4.6", "1.0-beta.4.7"] {
        let result = mirrorlist(config, v).unwrap();
        assert_eq!(result.lines().count(), 2);
        let tag = result.lines().last().unwrap().rsplit('/').next().unwrap();
        if v.ends_with(".6") {
            let rc = tag.strip_prefix("v1.0-beta.4.6-rc").unwrap();
            assert!((1..=9999).contains(&rc.parse::<usize>().unwrap()));
        } else {
            assert_eq!(tag, format!("v{v}"));
        }
        assert_eq!(mirrorlist(&result, v).unwrap(), result);
        assert!(!mirrorlist(config, "1.0-beta.4.3.2.1")
            .unwrap()
            .contains("github.com"));
        assert!(!mirrorlist("Server = https://example.org/repo", v)
            .unwrap()
            .contains("github.com"));
    }
}
