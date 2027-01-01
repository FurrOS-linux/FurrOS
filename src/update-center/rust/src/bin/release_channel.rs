#[cfg(test)]
use furros_update_tools::channel_sources::official;
use furros_update_tools::channel_sources::policy::{repository_tag, testing_tag, Channel};
use furros_update_tools::channel_sources::{
    activate, managed_arch, managed_ubuntu, re, read, source_data, tag, APT_LOCAL, APT_LOCAL_COPY,
    APT_LOCAL_DIRECT, ARCH_LIST, GITHUB, HOSTS, OLD,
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
fn release_assets(base: &str, entry: &Value, channel: Channel) -> Option<(String, Assets)> {
    let t = entry["tag_name"].as_str()?;
    // Only public entries with explicit GitHub flags can join a channel.
    if entry["draft"].as_bool()?
        || !tag(t)
        || !channel.accepts(entry["prerelease"].as_bool()? || testing_tag(t))
    {
        return None;
    }
    let names: Assets = entry["assets"]
        .as_array()?
        .iter()
        .filter(|v| v["state"] == "uploaded")
        .filter_map(|v| v["name"].as_str().map(str::to_owned))
        .collect();
    let required = if base == "arch" {
        ["furros.db", "furros.db.sig"]
    } else {
        ["InRelease", "Packages"]
    };
    required
        .iter()
        .all(|n| names.contains(*n))
        .then(|| (format!("{GITHUB}{t}"), names))
}

fn published(base: &str, channel: Channel) -> Result<BTreeMap<String, Assets>> {
    let mut releases = BTreeMap::new();
    for page in 1..=20 {
        let data: Value =
            serde_json::from_slice(&fetch(&format!("{API}?per_page=30&page={page}"))?)?;
        let list = data
            .as_array()
            .ok_or_else(|| err("Invalid response from the GitHub release registry."))?;
        for entry in list {
            if !entry.is_object() {
                return Err(err("Invalid release in the GitHub release registry."));
            }
            if let Some((url, assets)) = release_assets(base, entry, channel) {
                releases.insert(url, assets);
            }
        }
        if list.len() < 30 {
            break;
        }
    }
    Ok(releases)
}

fn candidates(
    base: &str,
    configured: &[String],
    channel: Channel,
    published: Option<BTreeMap<String, Assets>>,
    current: Channel,
) -> Vec<(String, Option<Assets>)> {
    let mut out: Vec<(String, Option<Assets>)> = vec![];
    let mut add = |url: String, assets: Option<Assets>| {
        if !out.iter().any(|(u, _)| u == &url) {
            out.push((url, assets));
        }
    };
    for url in configured {
        if url == OLD {
            continue;
        }
        if url.starts_with(GITHUB) {
            match &published {
                Some(known) => {
                    if let Some(files) = known.get(url) {
                        add(url.clone(), Some(files.clone()));
                    }
                }
                // During an API outage retain the previously selected release
                // only within its channel. A switch needs fresh metadata.
                None if channel == current
                    && (channel != Channel::Stable || !testing_tag(repository_tag(url))) =>
                {
                    add(url.clone(), None)
                }
                _ => {}
            }
        } else if channel.accepts(testing_tag(repository_tag(url))) {
            add(url.clone(), None);
        }
    }
    if let Some(published) = published {
        for (u, a) in published {
            add(u, Some(a));
        }
    }
    if base == "arch" {
        for host in HOSTS {
            if channel.accepts(false) {
                add(format!("https://{host}/repo/x86_64"), None);
            }
            if channel.accepts(true) {
                add(format!("https://{host}/repo/1.0-beta5/x86_64"), None);
            }
        }
    }
    out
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
    channel: Channel,
    current: Channel,
) -> Result<(Vec<String>, Option<String>)> {
    let registry = published(base, channel).ok();
    let candidates = candidates(base, configured, channel, registry, current);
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
fn execute(base: &str, action: &str, requested: Option<Channel>) -> Result<i32> {
    if action == "apply" && !root() {
        return Err(err("Run channel activation as root."));
    }
    let (configured, before) = if base == "arch" {
        managed_arch()?
    } else {
        managed_ubuntu()?
    };
    if before.is_empty() {
        if action == "show" {
            println!("custom");
            return Ok(0);
        }
        if requested.is_some() {
            return Err(err(
                "FurrOS sources are disabled or user-managed. No change was made.",
            ));
        }
        if action == "apply" {
            eprintln!("FurrOS: source configuration is managed by the user.");
            return Ok(4);
        }
        return Ok(3);
    }
    let current = Channel::current(&before, &configured)?;
    if action == "show" {
        println!("{}", current.name());
        return Ok(0);
    }
    let selected = requested.unwrap_or(current);
    let codename = if base == "ubuntu" {
        distro()?
    } else {
        String::new()
    };
    let (urls, version) = newest(base, &configured, &codename, selected, current)?;
    let Some(v) = version else {
        eprintln!(
            "FurrOS: no verified signed source is reachable for {}. Sources unchanged.",
            selected.name()
        );
        return Ok(5);
    };
    let local = if base == "arch" {
        let local = checked(&["/usr/bin/pacman", "-Q", "furros-branding"], 20)?;
        let f: Vec<_> = local.split_whitespace().collect();
        if f.len() != 2 || f[0] != "furros-branding" || !ver(f[1]) {
            return Err(err("Could not verify the installed FurrOS version."));
        }
        f[1].to_owned()
    } else {
        checked(
            &[
                "/usr/bin/dpkg-query",
                "-W",
                "-f=${Version}",
                "furros-branding",
            ],
            20,
        )?
    };
    let direction = compare(base, &v, &local)?;
    if direction < 0 {
        return Err(err(format!(
            "Channel {} offers {v}, older than installed {local}. No downgrade. Current channel unchanged.", selected.name()
        )));
    }
    if action == "plan" {
        println!("FurrOS · {} · {v} · {}", selected.name(), urls[0]);
    }
    if action == "check" || action == "plan" {
        if base == "arch" {
            if action == "check" && urls == configured {
                return Ok(3);
            }
            let status = arch_count(&urls, action == "plan")?;
            if status == 3 && requested.is_some() {
                return Err(err(
                    "Cannot check this channel with a custom pacman layout.",
                ));
            }
            return Ok(status);
        }
        println!("{}", i32::from(direction > 0));
        return Ok(0);
    }
    // A check never writes files. For activation, update the selection and
    // URLs together, even if latest currently resolves to stable.
    if base == "ubuntu" {
        prepare_local()?;
    }
    let after = selected.sources(base, &urls);
    if after != before {
        activate(&before, &after)?;
        eprintln!("FurrOS · {} · {v} · {}", selected.name(), urls[0]);
    }
    Ok(0)
}
// An invalid setting, failed compare or activation race must not silently
// fall through to an upgrade with the previous channel.
const CHANNEL_CONFLICT: i32 = 6;
const USAGE: &str =
    "usage: release_channel [-h] {arch,ubuntu} {apply,check,plan,show} [stable|testing|latest]";
fn invalid(message: &str) -> ! {
    eprintln!("{USAGE}\nrelease_channel: error: {message}");
    std::process::exit(2)
}
fn main() {
    furros_update_tools::show_version!();
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.iter().any(|x| matches!(x.as_str(), "-h" | "--help")) {
        println!("{USAGE}\n\nSelect the newest authenticated FurrOS repository for the installed base.\n\npositional arguments:\n  {{arch,ubuntu}}\n  {{apply,check,plan,show}}\n\noptions:\n  -h, --help          show this help message and exit");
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
    if !matches!(a[1].as_str(), "apply" | "check" | "plan" | "show") {
        invalid(&format!(
            "argument action: invalid choice: '{}' (choose from 'apply', 'check', 'plan', 'show')",
            a[1]
        ));
    }
    if a.len() > 3 || a.len() > 2 && a[1] == "show" {
        invalid(&format!("unrecognized arguments: {}", a[2..].join(" ")));
    }
    if a[0] != "arch" && a[1] == "plan" {
        invalid("The repository plan is available on Arch only.");
    }
    if a[1] == "apply" && !root() {
        eprintln!("Run channel activation as root.");
        std::process::exit(1);
    }
    let requested = a
        .get(2)
        .map(|name| Channel::parse(name).unwrap_or_else(|e| invalid(&e.to_string())));
    match execute(&a[0], &a[1], requested) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("FurrOS: {e}");
            std::process::exit(if a[1] == "apply" { CHANNEL_CONFLICT } else { 1 })
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_channels_require_explicit_metadata_and_complete_indexes() {
        let row = serde_json::json!({"tag_name": "v1.0", "draft": false, "prerelease": false,
            "assets": [{"name": "furros.db","state":"uploaded"}, {"name":"furros.db.sig","state":"uploaded"}]});
        for (tag, pre, testing) in [
            ("v1.0", false, false),
            ("v1.1", true, true),
            ("v1.1-rc2", false, true),
            ("v1.0-beta5", false, true),
            ("v1.0-beta.4.7", false, false),
        ] {
            let mut item = row.clone();
            item["tag_name"] = tag.into();
            item["prerelease"] = pre.into();
            for c in [Channel::Stable, Channel::Testing, Channel::Latest] {
                assert_eq!(
                    release_assets("arch", &item, c).is_some(),
                    c.accepts(testing)
                );
                assert!(release_assets("ubuntu", &item, c).is_none());
                let mut draft = item.clone();
                draft["draft"] = true.into();
                assert!(release_assets("arch", &draft, c).is_none());
            }
        }
        for field in ["draft", "prerelease", "assets", "tag_name"] {
            let mut broken = row.clone();
            broken[field] = Value::Null;
            assert!(release_assets("arch", &broken, Channel::Latest).is_none());
        }
        let mut bad = row.clone();
        bad["assets"][1]["state"] = "processing".into();
        assert!(release_assets("arch", &bad, Channel::Latest).is_none());
        let mut apt = row;
        apt["assets"][0]["name"] = "InRelease".into();
        apt["assets"][1]["name"] = "Packages".into();
        assert!(release_assets("ubuntu", &apt, Channel::Stable).is_some());
        assert!(release_assets("ubuntu", &apt, Channel::Testing).is_none());
    }
    #[test]
    fn channels_are_isolated_before_version_comparison() {
        let active = vec![
            "https://furros.ru/repo/1.0-beta5/x86_64".into(),
            "https://furros.online/repo/x86_64".into(),
        ];
        for (channel, count) in [
            (Channel::Stable, 3),
            (Channel::Testing, 3),
            (Channel::Latest, 6),
        ] {
            let choices = candidates("arch", &active, channel, None, Channel::Testing);
            assert_eq!(choices.len(), count);
            for (url, _) in choices {
                assert!(channel.accepts(testing_tag(repository_tag(&url))));
                assert!(official(&url, "arch"));
            }
            assert!(candidates("ubuntu", &[], channel, None, Channel::Stable).is_empty());
        }
    }
    #[test]
    fn deleted_or_filtered_github_releases_cannot_reenter_via_config() {
        let url = format!("{GITHUB}v1.0-beta5");
        let active = [url.clone()];
        for state in [Some(BTreeMap::new()), None] {
            let choices = candidates("arch", &active, Channel::Stable, state, Channel::Testing);
            assert!(!choices.iter().any(|(s, _)| s == &url));
        }
        let choices = candidates("arch", &active, Channel::Testing, None, Channel::Testing);
        assert!(choices.iter().any(|(s, _)| s == &url));
        assert!(!candidates(
            "arch",
            &active,
            Channel::Testing,
            Some(BTreeMap::new()),
            Channel::Testing
        )
        .iter()
        .any(|(s, _)| s == &url));
    }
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
