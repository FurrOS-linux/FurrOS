//! Signed NVIDIA 580xx package sets. Never mix versions or mirrors, and
//! inspect archive contents only after authenticating the detached signature.
use crate::{
    bootstrap::{capture, Scratch},
    finish, json, repository,
    signed::{self, Trust, REPO},
    Result, Value,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
fn version(text: &str) -> bool {
    let Some((release, revision)) = text.split_once('-') else {
        return false;
    };
    let fields: Vec<_> = release.split('.').collect();
    let parts: Vec<_> = revision.split('.').collect();
    (2..=3).contains(&fields.len())
        && fields[0] == "580"
        && (1..=2).contains(&parts.len())
        && !revision.starts_with('0')
        && fields
            .iter()
            .chain(parts.iter())
            .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
}
fn validate(rows: &str, name: &str, v: &str) -> Result<()> {
    for (field, expected) in [("pkgname", name), ("pkgver", v), ("arch", "x86_64")] {
        let prefix = format!("{field} = ");
        if !rows
            .lines()
            .filter_map(|line| line.strip_prefix(&prefix))
            .eq([expected])
        {
            return Err("NVIDIA package metadata mismatch");
        }
    }
    Ok(())
}
pub struct Set {
    pub names: Vec<&'static str>,
    pub tmp: Option<Scratch>,
    pub dependencies: Value,
}
impl Set {
    pub fn check_xorg(&self, plan: &str) -> Result<()> {
        let name = "nvidia-580xx-utils";
        let archive = signed::archive(self.path(), name)?;
        check_xorg(plan, package_version(&archive, name)?)
    }

    pub fn path(&self) -> &Path {
        self.tmp
            .as_ref()
            .map(|t| t.0.as_path())
            .unwrap_or(Path::new(REPO))
    }
}
fn package_version<'a>(file: &'a Path, name: &str) -> Result<&'a str> {
    file.file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(&format!("{name}-")))
        .and_then(|s| s.strip_suffix("-x86_64.pkg.tar.zst"))
        .filter(|v| version(v))
        .ok_or("invalid NVIDIA archive version")
}

#[path = "../../../xorg_compat.rs"]
mod xorg_compat;
use xorg_compat::{policy, video_abi, Policy};

// Resolve the actual target plan, including implicit Xorg dependencies
// of the display manager, before touching the destination disk.
fn check_xorg(plan: &str, package: &str) -> Result<()> {
    check_server(plan, |major| policy(package, major))
}

// Lite must not download hundreds of megabytes to reject every available
// legacy driver. The final plan including driver dependencies is checked too.
pub fn check_lite(plan: &str) -> Result<()> {
    check_server(plan, |major| {
        Some(if xorg_compat::unverified_family(major) {
            Policy::Unverified
        } else {
            Policy::Allow
        })
    })
}

fn check_server(plan: &str, decide: impl Fn(u32) -> Option<Policy>) -> Result<()> {
    for line in plan.lines() {
        if line.split_whitespace().next() != Some("xorg-server") {
            continue;
        }
        let major = video_abi(line).ok_or("cannot determine Xorg video driver ABI")?;
        match decide(major).ok_or("invalid NVIDIA package version")? {
            Policy::Allow => (),
            Policy::Incompatible => {
                return Err(
                    "Xorg video ABI 28 or newer is incompatible with NVIDIA 580 through 580.196.11",
                );
            }
            Policy::Unverified => {
                return Err("This NVIDIA 580xx version has not been verified with the selected Xorg video ABI");
            }
        }
    }
    Ok(())
}

#[test]
fn legacy_xorg_abi_is_checked_against_the_planned_server() {
    let plan =
        "sddm \nxorg-server X-ABI-VIDEODRV_VERSION=28.0 X-ABI-XINPUT_VERSION=26.0 x-server\n";
    assert!(check_lite(plan).is_err());
    assert!(check_lite("xorg-server 26.1 x-server").is_err());
    assert!(check_lite("xorg-server X-ABI-VIDEODRV_VERSION=25.2").is_ok());
    assert!(check_lite("xorg-xwayland x-server").is_ok());
    assert!(check_xorg(plan, "580.196.11-1").is_err());
    assert!(check_xorg(plan, "580.99-2").is_err());
    assert!(check_xorg(plan, "580.196.12-1")
        .unwrap_err()
        .contains("not been verified"));
    for version in ["580.196.11-1", "580.196.12-1"] {
        assert!(check_xorg("xorg-server x-server", version).is_err());
        assert!(check_xorg("xorg-server X-ABI-VIDEODRV_VERSION=25.2", version).is_ok());
        assert!(check_xorg("xorg-server-common \nxorg-xwayland x-server", version).is_ok());
    }
}

fn inspect(names: &[&str], path: &Path, trust: &Trust) -> Result<Value> {
    let mut revision = None;
    let mut info = Vec::new();
    for name in names {
        let file = signed::archive(path, name)?;
        let ver = package_version(&file, name)?;
        if revision
            .replace(ver.to_owned())
            .is_some_and(|old| old != ver)
        {
            return Err("inconsistent NVIDIA driver versions");
        }
        trust.verify(&file)?;
        let rows = capture(
            "/usr/bin/timeout",
            &[
                "15",
                "bsdtar",
                "-xOf",
                file.to_str().ok_or("invalid NVIDIA path")?,
                ".PKGINFO",
            ],
        )?;
        validate(&rows, name, ver)?;
        info.push(rows);
    }
    repository::dependencies(&json!(info))
}
struct Entry<'a> {
    file: &'a str,
    hash: &'a str,
    size: u64,
    sig: &'a str,
}
fn index<'a>(text: &'a str, names: &[&str]) -> Result<Vec<Entry<'a>>> {
    let mut found = BTreeMap::new();
    let mut revision = None;
    for block in text.split("%FILENAME%\n").skip(1) {
        let mut fields = BTreeMap::new();
        let mut parts = block.trim().split("\n\n");
        let file = parts.next().ok_or("missing NVIDIA filename")?;
        for part in parts {
            let (field, value) = part.split_once('\n').ok_or("invalid package description")?;
            if fields.insert(field, value).is_some() {
                return Err("duplicate package field");
            }
        }
        let Some(&name) = fields.get("%NAME%") else {
            continue;
        };
        if !names.contains(&name) {
            continue;
        }
        let get = |key| fields.get(key).copied().ok_or("missing NVIDIA record");
        let v = get("%VERSION%")?;
        let hash = get("%SHA256SUM%")?;
        let size = get("%CSIZE%")?
            .parse::<u64>()
            .map_err(|_| "invalid package size")?;
        let sig = get("%PGPSIG%")?;
        if !version(v)
            || revision.replace(v).is_some_and(|old| old != v)
            || get("%ARCH%")? != "x86_64"
            || file != format!("{name}-{v}-x86_64.pkg.tar.zst")
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || size == 0
            || size > 512 << 20
            || sig.is_empty()
            || sig.len() > 21848
            || !sig
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
            || found
                .insert(
                    name,
                    Entry {
                        file,
                        hash,
                        size,
                        sig,
                    },
                )
                .is_some()
        {
            return Err("invalid signed NVIDIA index");
        }
    }
    if found.len() != names.len() {
        return Err("incomplete signed driver set");
    }
    Ok(found.into_values().collect())
}
fn fetch(
    base: &str,
    name: &str,
    dir: &Path,
    size: u64,
    deadline: Instant,
    limit: u64,
) -> Result<()> {
    let secs = deadline
        .saturating_duration_since(Instant::now())
        .as_secs()
        .min(limit);
    if secs == 0 {
        return Err("driver download timed out");
    }
    capture(
        "/usr/bin/curl",
        &[
            "-q",
            "--silent",
            "--fail",
            "--globoff",
            "--location",
            "--max-redirs",
            "5",
            "--disallow-username-in-url",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            &secs.to_string(),
            "--speed-limit",
            "32768",
            "--speed-time",
            "12",
            "--max-filesize",
            &size.to_string(),
            "--output",
            dir.join(name).to_str().ok_or("invalid package path")?,
            "--",
            &format!("{base}/{name}"),
        ],
    )?;
    Ok(())
}
fn remote(url: &str, names: &[&str], trust: &Trust, end: Instant) -> Result<(Scratch, Value)> {
    let tmp = Scratch::new(Path::new("/tmp"))?;
    let dir = &tmp.0;
    fetch(url, "furros.db", dir, 2 << 20, end, 10)?;
    fetch(url, "furros.db.sig", dir, 16384, end, 10)?;
    let db = dir.join("furros.db");
    let rows = verified_index(
        &db,
        |file| trust.verify(file),
        |db| {
            capture(
                "/usr/bin/timeout",
                &[
                    "15",
                    "bsdtar",
                    "-xOf",
                    db.to_str().unwrap(),
                    "--include",
                    "*/desc",
                ],
            )
        },
    )?;
    for item in index(&rows, names)? {
        fetch(url, item.file, dir, item.size, end, 420)?;
        let mut archive =
            fs::File::open(dir.join(item.file)).map_err(|_| "missing NVIDIA archive")?;
        let mut sha = Sha256::new();
        if std::io::copy(&mut archive, &mut sha).ok() != Some(item.size)
            || format!("{:x}", sha.finalize()) != item.hash
        {
            return Err("NVIDIA archive checksum mismatch");
        }
        let b64 = dir.join("signature.b64");
        fs::write(&b64, item.sig).map_err(|_| "cannot stage signature")?;
        let decoded = Command::new("/usr/bin/base64")
            .arg("--decode")
            .arg(b64)
            .output()
            .map_err(|_| "cannot decode package signature")?;
        if !decoded.status.success() || decoded.stdout.is_empty() || decoded.stdout.len() > 16384 {
            return Err("invalid package signature");
        }
        fs::write(dir.join(format!("{}.sig", item.file)), decoded.stdout)
            .map_err(|_| "cannot write signature")?;
    }
    let deps = inspect(names, dir, trust)?;
    Ok((tmp, deps))
}
fn verified_index(
    db: &Path,
    verify: impl FnOnce(&Path) -> Result<()>,
    read: impl FnOnce(&Path) -> Result<String>,
) -> Result<String> {
    verify(db)?;
    read(db)
}
pub fn resolve(multi: bool, offline: bool) -> Result<Set> {
    let mut names = vec!["nvidia-580xx-dkms", "nvidia-580xx-utils"];
    if multi {
        names.push("lib32-nvidia-580xx-utils")
    }
    let trust = Trust::new()?;
    let repo = Path::new(REPO);
    resolve_from(
        names,
        offline,
        |names| inspect(names, repo, &trust),
        || mirrorlist(repo, &trust),
        |url, names, end| remote(url, names, &trust, end),
    )
}
fn resolve_from(
    names: Vec<&'static str>,
    offline: bool,
    local: impl FnOnce(&[&str]) -> Result<Value>,
    mirrors: impl FnOnce() -> Result<String>,
    mut download: impl FnMut(&str, &[&str], Instant) -> Result<(Scratch, Value)>,
) -> Result<Set> {
    if let Ok(dependencies) = local(&names) {
        return Ok(Set {
            names,
            tmp: None,
            dependencies,
        });
    }
    if offline {
        return Err("no complete signed NVIDIA driver set on ISO");
    }
    let end = Instant::now() + Duration::from_secs(420);
    for url in mirrors()?
        .lines()
        .filter_map(|s| s.strip_prefix("Server = "))
        .take(4)
    {
        if let Ok((tmp, dependencies)) = download(url, &names, end) {
            return Ok(Set {
                names,
                tmp: Some(tmp),
                dependencies,
            });
        }
    }
    Err("no complete verified NVIDIA driver set")
}
fn mirrorlist(repo: &Path, trust: &Trust) -> Result<String> {
    let mirror = signed::archive(repo, "furros-mirrorlist")?;
    trust.verify(&mirror)?;
    let list = capture(
        "/usr/bin/bsdtar",
        &[
            "-xOf",
            mirror.to_str().unwrap(),
            "etc/pacman.d/furros-mirrorlist",
        ],
    )?;
    let share = Path::new("/usr/share/furros");
    let version = fs::read_to_string(share.join("repository-version"))
        .or_else(|_| fs::read_to_string(share.join("build-version")))
        .map_err(|_| "missing repository version")?;
    finish::mirrorlist(&list, version.trim())
}
#[test]
fn exact_driver_version() {
    for s in ["580.22-1", "580.4.3-2.1"] {
        assert!(version(s))
    }
    for s in ["580.-1", "610.4-1", "580.3.2-0", "580.32-1/../"] {
        assert!(!version(s))
    }
    let good = "pkgname = driver\narch = x86_64\npkgver = 580.23-1";
    assert!(validate(good, "driver", "580.23-1").is_ok());
    assert!(validate(&format!("{good}\npkgname = other"), "driver", "580.23-1").is_err());
}
#[test]
fn signed_index_rejects_mixed_versions() {
    let desc = |name: &str, v: &str| {
        format!("%FILENAME%\n{name}-{v}-x86_64.pkg.tar.zst\n\n%NAME%\n{name}\n\n%ARCH%\nx86_64\n\n%VERSION%\n{v}\n\n%CSIZE%\n120\n\n%SHA256SUM%\n{}\n\n%PGPSIG%\nAAAA\n\n","a".repeat(64))
    };
    let one = desc("a", "580.123-1");
    assert!(index(&one, &["a"]).is_ok());
    assert!(index(&one, &["a", "b"]).is_err());
    assert!(index(&(one.clone() + &one), &["a"]).is_err());
    assert!(index(&one.replace("AAAA", ""), &["a"]).is_err());
    assert!(index(&one.replace("x86_64.pkg", "any.pkg"), &["a"]).is_err());
    assert!(index(&(one.clone() + &desc("b", "580.123-1")), &["a", "b"]).is_ok());
    assert!(index(&(one.clone() + &desc("b", "580.124-1")), &["a", "b"]).is_err());
    assert!(index(&one.replace("a-580", "../a-580"), &["a"]).is_err());
}

#[test]
fn embedded_drivers_do_not_need_a_network() {
    for offline in [true, false] {
        let selected = resolve_from(
            vec!["driver"],
            offline,
            |_| Ok(json!(["linux-headers"])),
            || panic!(),
            |_, _, _| panic!(),
        )
        .unwrap();
        assert_eq!(selected.path(), Path::new(REPO));
        assert_eq!(selected.dependencies, json!(["linux-headers"]));
    }
    assert!(resolve_from(
        vec!["driver"],
        true,
        |_| Err("missing"),
        || panic!(),
        |_, _, _| panic!()
    )
    .is_err());
    assert!(verified_index(Path::new("furros.db"), |_| Err("unsigned"), |_| panic!()).is_err());
}
#[test]
fn mirrors_must_offer_the_complete_driver_set() {
    let all = vec![
        "nvidia-580xx-dkms",
        "nvidia-580xx-utils",
        "lib32-nvidia-580xx-utils",
    ];
    let mut requests = vec![];
    let result = resolve_from(
        all.clone(),
        false,
        |_| Err("missing"),
        || Ok("Server = https://one.example\nServer = https://two.example\n".into()),
        |url, names, _| {
            assert_eq!(names, all);
            requests.push(url.to_owned());
            Err("incomplete")
        },
    );
    assert!(result.is_err());
    assert_eq!(requests, ["https://one.example", "https://two.example"]);
}
