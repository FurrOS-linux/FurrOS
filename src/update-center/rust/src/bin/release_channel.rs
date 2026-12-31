#[cfg(test)]
use furros_update_tools::channel_sources::official;
use furros_update_tools::channel_sources::{
    activate, managed_arch, managed_ubuntu, re, read, source_data, tag, APT_LIST, APT_LOCAL,
    APT_LOCAL_COPY, APT_LOCAL_DIRECT, ARCH_LIST, GITHUB, HOSTS, OLD,
};
#[path = "../../../../signed_status.rs"]
mod signed_status;

use furros_update_tools::{checked, err, root, run, Result};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Stdio},
};
const API: &str = "https://api.github.com/repos/FurrOS-linux/FurrOS/releases";
const SIGNER: &str = "5F0751FABFB70AB57362FFB4B72F620D0762C85A";
const SPLIT: &[&str] = &[
    "academy",
    "branding",
    "control-center",
    "core",
    "desktop",
    "drivers",
    "keyring",
    "mirrorlist",
    "report",
    "staya",
    "update",
    "wallpapers",
];
type Fields = BTreeMap<String, String>;
type Index = BTreeMap<String, Fields>;
type Assets = BTreeSet<String>;
fn ver(s: &str) -> bool {
    re(r"^[0-9][A-Za-z0-9.+_:~-]{0,95}$", s)
}
fn fetch(url: &str) -> Result<Vec<u8>> {
    let o = run(
        &[
            "/usr/bin/curl",
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--max-redirs",
            "4",
            "--connect-timeout",
            "4",
            "--max-time",
            "8",
            "--max-filesize",
            "4194304",
            "--",
            url,
        ],
        10,
    )?;
    if !o.status.success() || o.stdout.len() > 4194304 {
        return Err(err("Repository fetch failed"));
    }
    Ok(o.stdout)
}
fn fields(data: &str, sep: &str) -> Fields {
    data.lines()
        .filter(|l| !l.starts_with([' ', '\t']))
        .filter_map(|l| l.split_once(sep))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}
fn value<'a>(f: &'a Fields, k: &str) -> &'a str {
    f.get(k).map(String::as_str).unwrap_or("")
}
fn distro() -> Result<String> {
    let s = fields(&fs::read_to_string("/etc/os-release")?, "=");
    if !value(&s, "ID_LIKE")
        .trim_matches(['\'', '"'])
        .split_whitespace()
        .any(|v| v == "ubuntu")
    {
        return Err(err("Expected an Ubuntu-based FurrOS installation."));
    }
    Ok(value(&s, "VERSION_CODENAME")
        .trim_matches(['\'', '"'])
        .into())
}
fn published(base: &str) -> Result<BTreeMap<String, Assets>> {
    let req: Vec<&str> = if base == "arch" {
        vec!["furros.db", "furros.db.sig"]
    } else {
        vec!["InRelease", "Packages"]
    };
    let mut releases = BTreeMap::new();
    for page in 1..=20 {
        let data: Value =
            serde_json::from_slice(&fetch(&format!("{API}?per_page=30&page={page}"))?)?;
        let list = data
            .as_array()
            .ok_or_else(|| err("Invalid response from the GitHub release registry."))?;
        for i in list {
            if !i.is_object() {
                return Err(err("Invalid release in the GitHub release registry."));
            }
            let Some(t) = i["tag_name"].as_str() else {
                continue;
            };
            if i["draft"].as_bool().unwrap_or(false) || !tag(t) {
                continue;
            }
            let names: Assets = i["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v["state"] == "uploaded")
                .filter_map(|v| v["name"].as_str().map(str::to_owned))
                .collect();
            if req.iter().all(|v| names.contains(*v)) {
                releases.insert(format!("{GITHUB}{t}"), names);
            }
        }
        if list.len() < 30 {
            break;
        }
    }
    Ok(releases)
}
fn verify(base: &str, args: &[&str]) -> Result<()> {
    let key = if base == "arch" {
        "/usr/share/pacman/keyrings/furros.gpg"
    } else {
        "/usr/share/keyrings/furros-archive-keyring.gpg"
    };
    let m = fs::symlink_metadata(key)?;
    if !m.is_file() {
        return Err(err(format!("Missing package signing key: {key}")));
    }
    let mut a = vec!["/usr/bin/gpgv", "--status-fd", "1", "--keyring", key];
    a.extend_from_slice(args);
    let status = checked(&a, 20)?;
    if !signed_status::signed_by(&status, SIGNER) {
        return Err(err("Unexpected FurrOS repository signature."));
    }
    Ok(())
}
fn index_descriptions(listing: &str) -> Result<Index> {
    let mut out = Index::new();
    let mut item = Fields::new();
    let mut current = None;
    let flush = |i: &mut Index, f: &mut Fields| -> Result<()> {
        if f.is_empty() {
            return Ok(());
        }
        let n = f
            .get("%NAME%")
            .filter(|n| !n.is_empty())
            .ok_or_else(|| err("Missing Arch package name."))?
            .clone();
        if i.insert(n, std::mem::take(f)).is_some() {
            return Err(err("Repeated Arch package name."));
        }
        Ok(())
    };
    for raw in listing.trim().split("\n\n") {
        let Some((key, val)) = raw.trim().split_once('\n') else {
            return Err(err("Invalid Arch index field."));
        };
        if key == "%FILENAME%" {
            flush(&mut out, &mut item)?;
            current = Some(())
        }
        if current.is_none() || item.insert(key.into(), val.trim_end().into()).is_some() {
            return Err(err("Invalid Arch index field."));
        }
    }
    flush(&mut out, &mut item)?;
    Ok(out)
}
fn compare(base: &str, a: &str, b: &str) -> Result<i32> {
    if a == b {
        return Ok(0);
    }
    if base == "arch" {
        return Ok(checked(&["/usr/bin/vercmp", a, b], 20)?.parse()?);
    }
    for (op, res) in [("gt", 1), ("lt", -1)] {
        let o = run(&["/usr/bin/dpkg", "--compare-versions", a, op, b], 10)?;
        if o.status.success() {
            return Ok(res);
        }
        if o.status.code() != Some(1) {
            return Err(err("Version comparison failed."));
        }
    }
    Ok(0)
}
fn require_split(index: &Index, assets: Option<&Assets>) -> Result<()> {
    for n in SPLIT {
        let name = format!("furros-{n}");
        let f = index
            .get(&name)
            .ok_or_else(|| err(format!("Incomplete Arch repository. Missing {name}")))?;
        let (version, arch, filename) = (
            value(f, "%VERSION%"),
            value(f, "%ARCH%"),
            value(f, "%FILENAME%"),
        );
        if !["any", "x86_64"].contains(&arch)
            || !ver(version)
            || filename
                != format!(
                    "{name}-{}-{arch}.pkg.tar.zst",
                    version.rsplit(':').next().unwrap()
                )
            || !re("^[a-f0-9]{64}$", value(f, "%SHA256SUM%"))
            || compare("arch", version, "1.0.r202612260000-1")? < 0
            || assets
                .is_some_and(|a| !a.contains(filename) || !a.contains(&format!("{filename}.sig")))
        {
            return Err(err(format!(
                "Invalid split package or signature metadata for {name}"
            )));
        }
    }
    Ok(())
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn arch_version(work: &Path, url: &str, assets: Option<&Assets>) -> Result<(String, String)> {
    let db = work.join("furros.db");
    let sig = work.join("furros.db.sig");
    let raw = fetch(&format!("{url}/furros.db"))?;
    fs::write(&db, &raw)?;
    fs::write(&sig, fetch(&format!("{url}/furros.db.sig"))?)?;
    let d = db.to_str().ok_or_else(|| err("Bad path"))?;
    let s = sig.to_str().ok_or_else(|| err("Bad path"))?;
    verify("arch", &[s, d])?;
    let idx = index_descriptions(&checked(&["/usr/bin/bsdtar", "-xOf", d, "*/desc"], 20)?)?;
    if assets.is_some_and(|a| idx.values().any(|f| !a.contains(value(f, "%FILENAME%")))) {
        return Err(err(
            "An Arch package listed in the signed index is missing from the release.",
        ));
    }
    if idx.contains_key("furros-core")
        || idx.contains_key("furros-update")
        || Path::new("/usr/lib/furros/update-center/update_safety.sh").is_file()
    {
        require_split(&idx, assets)?
    }
    let f = idx
        .get("furros-branding")
        .ok_or_else(|| err("No unique furros-branding package in the Arch index."))?;
    let (v, n) = (value(f, "%VERSION%"), value(f, "%FILENAME%"));
    if value(f, "%NAME%") != "furros-branding"
        || value(f, "%ARCH%") != "x86_64"
        || !ver(v)
        || ![
            format!("furros-branding-{v}-x86_64.pkg.tar.zst"),
            format!(
                "furros-branding-{}-x86_64.pkg.tar.zst",
                v.rsplit(':').next().unwrap()
            ),
        ]
        .iter()
        .any(|x| x == n)
        || !re("^[a-f0-9]{64}$", value(f, "%SHA256SUM%"))
        || assets.is_some_and(|a| !a.contains(n) || !a.contains(&format!("{n}.sig")))
    {
        return Err(err(
            "No compatible signed furros-branding package in the Arch repository.",
        ));
    }
    Ok((v.into(), digest(&raw)))
}
fn ubuntu_version(
    work: &Path,
    url: &str,
    assets: Option<&Assets>,
    codename: &str,
) -> Result<(String, String)> {
    let signed = work.join("InRelease");
    let plain = work.join("Release");
    fs::write(&signed, fetch(&format!("{url}/InRelease"))?)?;
    verify(
        "ubuntu",
        &[
            "--output",
            plain.to_str().unwrap(),
            signed.to_str().unwrap(),
        ],
    )?;
    let meta = fs::read_to_string(plain)?;
    let head = fields(&meta, ": ");
    if codename.is_empty()
        || value(&head, "Codename") != codename
        || value(&head, "Origin") != "FurrOS"
    {
        return Err(err("Ubuntu repository targets a different base."));
    }
    let packages = fetch(&format!("{url}/Packages"))?;
    let hash = digest(&packages);
    let len = packages.len().to_string();
    let r = Regex::new(r"(?m)^SHA256:\n((?:[ \t][^\n]*\n)+)")?;
    let matched = r.captures(&meta).is_some_and(|c| {
        c[1].lines().any(|l| {
            l.split_whitespace().collect::<Vec<_>>() == [hash.as_str(), len.as_str(), "Packages"]
        })
    });
    if !matched {
        return Err(err("Packages does not match the signed Ubuntu index."));
    }
    let text = String::from_utf8(packages)?;
    let stanzas: Vec<_> = text.trim().split("\n\n").map(|v| fields(v, ": ")).collect();
    let filename = |f: &Fields| value(f, "Filename").trim_start_matches("./").to_owned();
    if assets.is_some_and(|a| stanzas.iter().any(|f| !a.contains(&filename(f)))) {
        return Err(err(
            "An Ubuntu package listed in the signed index is missing from the release.",
        ));
    }
    let m: Vec<_> = stanzas
        .iter()
        .filter(|f| value(f, "Package") == "furros-branding")
        .collect();
    if m.len() != 1 {
        return Err(err(
            "No unique furros-branding package in the Ubuntu index.",
        ));
    }
    let f = m[0];
    let v = value(f, "Version");
    let n = filename(f);
    if value(f, "Architecture") != "amd64"
        || !ver(v)
        || !re(r"^furros-branding_[A-Za-z0-9.+:~-]+_amd64\.deb$", &n)
        || assets.is_some_and(|a| !a.contains(&n))
    {
        return Err(err(
            "No compatible signed furros-branding package in the Ubuntu repository.",
        ));
    }
    Ok((v.into(), hash))
}
#[derive(Clone, Debug)]
struct Repository {
    url: String,
    version: String,
    digest: String,
    order: usize,
}
fn repository_tag(url: &str) -> &str {
    url.strip_prefix(GITHUB).unwrap_or_else(|| {
        url.split("/repo/")
            .nth(1)
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("")
    })
}
fn open_beta(url: &str) -> bool {
    matches!(repository_tag(url), "1.0-beta5" | "v1.0-beta5")
}
fn release_order(url: &str) -> (Vec<u64>, bool, Vec<u64>, u8, u64) {
    let t = if open_beta(url) {
        "1.0-beta.5"
    } else {
        repository_tag(url)
    };
    let r = Regex::new(r"^v?(\d+(?:\.\d+)*)(?:-beta(?:\.(\d+(?:\.\d+)*))?)?(?:-(rc|r)(\d+))?$")
        .unwrap();
    let Some(c) = r.captures(t) else {
        return (vec![], false, vec![], 0, 0);
    };
    let nums = |n| {
        c.get(n)
            .map(|m| {
                m.as_str()
                    .split('.')
                    .filter_map(|x| x.parse::<u64>().ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    (
        nums(1),
        !t.contains("-beta"),
        nums(2),
        match c.get(3).map(|v| v.as_str()) {
            Some("rc") => 0,
            Some("r") => 2,
            _ => 1,
        },
        c.get(4).and_then(|v| v.as_str().parse().ok()).unwrap_or(0),
    )
}
fn newest(
    base: &str,
    configured: &[String],
    codename: &str,
) -> Result<(Vec<String>, Option<String>)> {
    let published = published(base);
    let mut candidates: Vec<(String, Option<Assets>)> = vec![];
    for u in configured {
        if u != OLD
            && (!u.starts_with(GITHUB)
                || published
                    .as_ref()
                    .map(|p| p.contains_key(u))
                    .unwrap_or(true))
            && !candidates.iter().any(|x| &x.0 == u)
        {
            candidates.push((u.clone(), None))
        }
    }
    if let Ok(p) = published {
        for (u, a) in p {
            if let Some(x) = candidates.iter_mut().find(|x| x.0 == u) {
                x.1 = Some(a)
            } else {
                candidates.push((u, Some(a)))
            }
        }
    }
    if base == "arch" {
        for host in HOSTS {
            let u = format!("https://{host}/repo/x86_64");
            if !candidates.iter().any(|x| x.0 == u) {
                candidates.push((u, None))
            }
        }
    }
    // Keep Beta 5 opt-in, including when a versioned mirror is unavailable.
    let beta = configured.iter().any(|url| open_beta(url));
    candidates.retain(|(url, _)| open_beta(url) == beta);
    let mut available = vec![];
    for (offset, batch) in candidates.chunks(8).enumerate() {
        std::thread::scope(|s| {
            let hs: Vec<_> = batch
                .iter()
                .enumerate()
                .map(|(n, (url, assets))| {
                    s.spawn(move || -> Result<Repository> {
                        let work = tempfile::Builder::new()
                            .prefix("furros-channel-")
                            .tempdir()?;
                        let (version, digest) = if base == "arch" {
                            arch_version(work.path(), url, assets.as_ref())?
                        } else {
                            ubuntu_version(work.path(), url, assets.as_ref(), codename)?
                        };
                        Ok(Repository {
                            url: url.clone(),
                            version,
                            digest,
                            order: offset * 8 + n,
                        })
                    })
                })
                .collect();
            for h in hs {
                if let Ok(Ok(v)) = h.join() {
                    available.push(v)
                }
            }
        })
    }
    let Some(mut selected) = available.first() else {
        return Ok((vec![], None));
    };
    for a in &available {
        let c = compare(base, &a.version, &selected.version)?;
        if c > 0
            || c == 0
                && (release_order(&a.url), std::cmp::Reverse(a.order))
                    > (
                        release_order(&selected.url),
                        std::cmp::Reverse(selected.order),
                    )
        {
            selected = a
        }
    }
    let mut urls = vec![selected.url.clone()];
    urls.extend(
        available
            .iter()
            .filter(|r| r.digest == selected.digest && r.url != selected.url)
            .map(|r| r.url.clone()),
    );
    Ok((urls, Some(selected.version.clone())))
}
fn prepare_local() -> Result<()> {
    let Ok(Some(v)) = read(APT_LOCAL) else {
        return Ok(());
    };
    if String::from_utf8_lossy(&v).trim() == APT_LOCAL_DIRECT {
        let new = String::from_utf8(v.clone())?
            .replace(APT_LOCAL_DIRECT, APT_LOCAL_COPY)
            .into_bytes();
        activate(
            &BTreeMap::from([(APT_LOCAL.into(), Some(v))]),
            &BTreeMap::from([(APT_LOCAL.into(), Some(new))]),
        )?
    }
    Ok(())
}
fn arch_count(urls: &[String], plan: bool) -> Result<i32> {
    let scratch = tempfile::Builder::new()
        .prefix("furros-checkupdates-")
        .tempdir()?;
    let p = scratch.path();
    let config = p.join("pacman.conf");
    let mirrors = p.join("mirrorlist");
    let db = p.join("db");
    let text = fs::read_to_string("/etc/pacman.conf")?;
    let regex = Regex::new(
        r"(?m)^[ \t]*Include[ \t]*=[ \t]*/etc/pacman\.d/furros-mirrorlist[ \t]*(?:#.*)?$",
    )?;
    if regex.find_iter(&text).count() != 1 {
        return Ok(3);
    }
    fs::write(
        &config,
        regex
            .replace_all(&text, format!("Include = {}", mirrors.display()))
            .as_bytes(),
    )?;
    fs::write(
        &mirrors,
        source_data("arch", urls)[ARCH_LIST].as_ref().unwrap(),
    )?;
    let sys = checked(&["/usr/bin/pacman-conf", "DBPath"], 20)?;
    fs::create_dir(&db)?;
    symlink(
        Path::new(if sys.is_empty() {
            "/var/lib/pacman"
        } else {
            &sys
        })
        .join("local"),
        db.join("local"),
    )?;
    let c = config.to_str().unwrap();
    let d = db.to_str().unwrap();
    let o = Command::new("/usr/bin/timeout")
        .args([
            "-k",
            "3",
            "120",
            "/usr/bin/fakeroot",
            "--",
            "/usr/bin/pacman",
            "-Sy",
            "--config",
            c,
            "--dbpath",
            d,
            "--disable-sandbox-filesystem",
            "--logfile",
            "/dev/null",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if !o.success() {
        return Err(err("Could not synchronize temporary pacman databases."));
    }
    let q = run(
        &["/usr/bin/pacman", "-Qu", "--config", c, "--dbpath", d],
        30,
    )?;
    if !q.status.success()
        && !(q.status.code() == Some(1) && q.stdout.is_empty() && q.stderr.is_empty())
    {
        return Err(err("Could not read pending pacman updates."));
    }
    let out = String::from_utf8(q.stdout)?;
    if plan {
        println!(
            "{}",
            if out.trim().is_empty() {
                "No pending pacman updates."
            } else {
                out.trim()
            }
        )
    } else {
        println!(
            "{}",
            out.lines()
                .filter(|l| !l.is_empty() && !re(r"\[.*\]", l))
                .count()
        )
    }
    Ok(0)
}
fn execute(base: &str, action: &str) -> Result<i32> {
    if !["arch", "ubuntu"].contains(&base)
        || !["apply", "check", "plan"].contains(&action)
        || action == "plan" && base != "arch"
    {
        return Ok(2);
    }
    if action == "apply" && !root() {
        return Err(err("Run channel activation as root."));
    }
    let (configured, before) = if base == "arch" {
        managed_arch()?
    } else {
        managed_ubuntu()?
    };
    if before.is_empty() {
        if action == "apply" {
            eprintln!("FurrOS: source configuration is managed by the user.");
            return Ok(4);
        }
        return Ok(3);
    }
    let codename = if base == "ubuntu" {
        distro()?
    } else {
        "".into()
    };
    if base == "ubuntu" && action == "apply" {
        prepare_local()?;
    }
    let (urls, version) = newest(base, &configured, &codename)?;
    let Some(v) = version else {
        eprintln!("FurrOS: no verified signed source is reachable.");
        return Ok(5);
    };
    if base == "arch" && Path::new("/usr/local/bin/furros-control-center").is_file() {
        let local = checked(&["/usr/bin/pacman", "-Q", "furros-branding"], 20)?;
        let f: Vec<_> = local.split_whitespace().collect();
        if f.len() == 2 && compare("arch", &v, f[1])? < 0 {
            return Err(err(
                "The signed repository is older than the installed system.",
            ));
        }
    }
    if action == "plan" {
        println!("FurrOS · {v} · {}", urls[0]);
        return arch_count(&urls, true);
    }
    if action == "check" {
        if base == "arch" {
            return if urls == configured {
                Ok(3)
            } else {
                arch_count(&urls, false)
            };
        }
        let cur = checked(
            &[
                "/usr/bin/dpkg-query",
                "-W",
                "-f=${Version}",
                "furros-branding",
            ],
            20,
        )?;
        println!("{}", i32::from(compare("ubuntu", &v, &cur)? > 0));
    } else if urls != configured || base == "ubuntu" && before[APT_LIST].is_none() {
        activate(&before, &source_data(base, &urls))?;
        eprintln!("FurrOS: {v} · {}", urls[0])
    }
    Ok(0)
}
const USAGE: &str = "usage: release_channel [-h] {arch,ubuntu} {apply,check,plan}";
fn invalid(message: &str) -> ! {
    eprintln!("{USAGE}\nrelease_channel: error: {message}");
    std::process::exit(2)
}
fn main() {
    furros_update_tools::show_version!();
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.iter().any(|x| matches!(x.as_str(), "-h" | "--help")) {
        println!("{USAGE}\n\nSelect the newest authenticated FurrOS repository for the installed base.\n\npositional arguments:\n  {{arch,ubuntu}}\n  {{apply,check,plan}}\n\noptions:\n  -h, --help          show this help message and exit");
        return;
    }
    if a.is_empty() {
        invalid("the following arguments are required: base, action");
    }
    if !matches!(a[0].as_str(), "arch" | "ubuntu") {
        invalid(&format!(
            "argument base: invalid choice: '{}' (choose from 'arch', 'ubuntu')",
            a[0]
        ));
    }
    if a.len() == 1 {
        invalid("the following arguments are required: action");
    }
    if !matches!(a[1].as_str(), "apply" | "check" | "plan") {
        invalid(&format!(
            "argument action: invalid choice: '{}' (choose from 'apply', 'check', 'plan')",
            a[1]
        ));
    }
    if a.len() > 2 {
        invalid(&format!("unrecognized arguments: {}", a[2..].join(" ")));
    }
    if a[0] != "arch" && a[1] == "plan" {
        invalid("The repository plan is available on Arch only.");
    }
    if a[1] == "apply" && !root() {
        eprintln!("Run channel activation as root.");
        std::process::exit(1);
    }
    match execute(&a[0], &a[1]) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("FurrOS: {e}");
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources() {
        assert!(official("https://furros.xyz/repo/x86_64", "arch"));
        assert!(!official(
            "https://furros.xyz.evil.test/repo/x86_64",
            "arch"
        ));
        assert!(!official("https://furros.xyz/repo/../x86_64", "arch"));
        assert!(!official("https://furros.xyz/repo/./apt/amd64", "ubuntu"));
        assert!(official(
            "https://furros.ru/repo/1.0-beta.4.7-rc2/apt/amd64",
            "ubuntu"
        ));
        assert!(official(&format!("{GITHUB}v1.0-beta.4.7"), "arch"));
        assert!(!official(&format!("{GITHUB}../evil"), "arch"));
    }
    #[test]
    fn orders() {
        let beta = format!("{GITHUB}v1.0-beta5");
        let mirror = "https://furros.ru/repo/1.0-beta5/x86_64";
        assert!(open_beta(&beta) && open_beta(mirror));
        assert_eq!(release_order(&beta), release_order(mirror));
        assert!(release_order(&beta) > release_order(&format!("{GITHUB}v1.0-beta.4.7")));
        assert!(release_order(&beta) < release_order(&format!("{GITHUB}v1.0")));
        for bad in ["1.0-beta50", "1.0-beta5x", "1.0-beta5-rc1"] {
            let url = format!("{GITHUB}v{bad}");
            assert!(!open_beta(&url));
            assert!(release_order(&url).0.is_empty());
        }
        assert!(
            release_order(&format!("{GITHUB}v1.0-beta.4.7"))
                > release_order(&format!("{GITHUB}v1.0-beta.4.6-rc4"))
        );
    }
    #[test]
    fn parse_index() {
        let f = "%FILENAME%\na.pkg\n\n%NAME%\na\n\n%VERSION%\n1\n";
        assert!(index_descriptions(f).unwrap().contains_key("a"));
    }
}
