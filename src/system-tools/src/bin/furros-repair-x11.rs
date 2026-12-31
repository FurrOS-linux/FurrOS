use furros_system_tools::{capture, status};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const PACMAN: &str = "/usr/bin/pacman";
const ARCHIVE: [(&str, &str, &str, &str); 3] = [
    (
        "xorg-server",
        "21.1.26-1",
        "c8d70926b7de62507a655fa197a11510139af78823c0273edb6cd63808bd843b",
        "13d91d07909fb1d1e0364fe6b86d78c8caee9f279ca6ebb922dd25be213a3078",
    ),
    (
        "xorg-server-common",
        "21.1.26-1",
        "e6190e8f67709bfb1aca5a21440c9bdce8e8fc887489c0933298b202a863cfe4",
        "366cb92c590c3e9f00eda29171c1435b6401dd16016d06970cb18d546f6b01d6",
    ),
    (
        "xf86-input-libinput",
        "1.5.0-1",
        "48fc49baba870d66eb88ef59cd333287841079bc738ab61f6469265928e635fe",
        "0b1ae296660bfc4399ae44f56d3834b37d72ae218b50a12d8e9437d31fdbcd9f",
    ),
];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn versions(restored: bool) -> BTreeMap<String, String> {
    let mut v = BTreeMap::from([("nvidia-580xx-utils".into(), "580.196.11-1".into())]);
    for (name, target, _, _) in ARCHIVE {
        v.insert(
            name.into(),
            if restored {
                target
            } else if name == "xf86-input-libinput" {
                "1.5.0-3"
            } else {
                "26.1.0-4"
            }
            .into(),
        );
    }
    v
}
fn msg(key: &str) -> String {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| env::var(k).ok())
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let lang = lang.split(['.', '_']).next().unwrap_or("").to_lowercase();
    let i = ["ru", "en", "pl", "es", "de"]
        .iter()
        .position(|v| *v == lang)
        .unwrap_or(1);
    let m: Value = serde_json::from_str(include_str!("../x11_messages.json")).unwrap();
    m[key][i].as_str().unwrap().into()
}
fn require(check: bool, key: &str) -> Result<()> {
    if check {
        Ok(())
    } else {
        Err(msg(key).into())
    }
}
fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("LC_ALL", "C").env("PATH", "/usr/bin:/bin");
    cmd
}
fn read(program: &str, args: &[&str]) -> Result<String> {
    capture(command(program).args(args).stdin(Stdio::null()), 60)
        .map(|s| s.trim().into())
        .ok_or_else(|| format!("{program} failed").into())
}
fn persistent(cmdline: &str, fs: &str, options: &str) -> Result<()> {
    require(
        !cmdline
            .split_whitespace()
            .any(|a| a == "systemd.volatile=overlay")
            && !matches!(
                fs,
                "overlay" | "tmpfs" | "ramfs" | "squashfs" | "erofs" | "aufs"
            ),
        "temporary",
    )?;
    require(
        !fs.is_empty() && options.split(',').any(|a| a == "rw"),
        "writable",
    )
}
fn system() -> Result<()> {
    persistent(
        &fs::read_to_string("/proc/cmdline")?,
        &read("/usr/bin/findmnt", &["-nro", "FSTYPE", "/"])?,
        &read("/usr/bin/findmnt", &["-nro", "OPTIONS", "/"])?,
    )?;
    require(!Path::new("/run/archiso").exists(), "live")?;
    let release = fs::read_to_string("/usr/share/furros/build-version")?;
    let release = release.trim();
    require(
        matches!(
            release,
            "1.0-beta.4.6" | "1.0-beta.4.7" | "1.0-beta.4.7-rc2" | "1.0-beta5"
        ) && env::consts::ARCH == "x86_64"
            && Path::new(PACMAN).is_file(),
        "scope",
    )?;
    println!("FurrOS {release} · {}", read("/usr/bin/uname", &["-r"])?);
    Ok(())
}
fn installed() -> Result<BTreeMap<String, String>> {
    let names = versions(false);
    Ok(read(PACMAN, &["-Q"])?
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(k, _)| names.contains_key(*k))
        .map(|(k, v)| (k.into(), v.into()))
        .collect())
}
fn policy_ok(values: &str) -> bool {
    let v: HashSet<_> = values.split_whitespace().collect();
    v.contains("PackageTrustedOnly")
        && !v.contains("PackageTrustAll")
        && (v.contains("PackageRequired") || v.contains("PackageOptional"))
        && !v.contains("PackageNever")
}
use std::collections::HashSet;
fn check_policy() -> Result<()> {
    let mut v = read("/usr/bin/pacman-conf", &["LocalFileSigLevel"])?;
    if v.is_empty() {
        v = read("/usr/bin/pacman-conf", &["SigLevel"])?
    }
    require(policy_ok(&v), "trust")
}
fn matches(path: &Path, digest: &str) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return false;
    }
    fs::read(path).is_ok_and(|b| format!("{:x}", Sha256::digest(&b)) == digest)
}
fn obtain(folder: &Path, name: &str, filename: &str, digest: &str) -> Result<PathBuf> {
    let output = folder.join(filename);
    let cached = Path::new("/var/cache/pacman/pkg").join(filename);
    if matches(&cached, digest) {
        fs::write(&output, fs::read(cached)?)?;
    } else {
        let mut cmd = command("/usr/bin/curl");
        cmd.args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "15",
            "--max-time",
            "120",
            "--max-filesize",
            "8388608",
            "--output",
        ])
        .arg(&output)
        .arg(format!(
            "https://archive.archlinux.org/packages/x/{name}/{filename}"
        ));
        if !status(&mut cmd, 125.0) {
            return Err("curl failed".into());
        }
    }
    if !matches(&output, digest) {
        return Err(format!("{} · {filename}", msg("checksum")).into());
    }
    Ok(output)
}
fn exact_plan(text: &str) -> bool {
    let wanted: BTreeSet<_> = ARCHIVE
        .iter()
        .map(|(name, v, _, _)| format!("{name} {v}"))
        .collect();
    let got: BTreeSet<_> = text.lines().map(str::to_owned).collect();
    text.lines().count() == wanted.len() && got == wanted
}
fn prepare(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut keys = PathBuf::from("/usr/share/pacman/keyrings/archlinux.gpg");
    let mut first = [0; 80];
    let n = fs::File::open(&keys)?.read(&mut first)?;
    if String::from_utf8_lossy(&first[..n])
        .trim_start()
        .starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----")
    {
        let ring = folder.join("archlinux.gpg");
        if !status(
            command("/usr/bin/gpg")
                .args(["--no-options", "--batch", "--homedir"])
                .arg(folder)
                .args(["--dearmor", "--output"])
                .arg(&ring)
                .arg(&keys),
            30.0,
        ) {
            return Err("gpg failed".into());
        }
        keys = ring
    }
    let mut paths = Vec::new();
    for (name, version, sha, sig_sha) in ARCHIVE {
        let filename = format!("{name}-{version}-x86_64.pkg.tar.zst");
        let p = obtain(folder, name, &filename, sha)?;
        let sig = obtain(folder, name, &format!("{filename}.sig"), sig_sha)?;
        if !status(
            command("/usr/bin/gpgv")
                .arg("--homedir")
                .arg(folder)
                .arg("--keyring")
                .arg(&keys)
                .arg(sig)
                .arg(&p),
            30.0,
        ) {
            return Err("gpgv failed".into());
        }
        paths.push(p)
    }
    let plan = capture(
        command(PACMAN)
            .args(["-Up", "--noconfirm", "--print-format", "%n %v", "--"])
            .args(&paths)
            .stdin(Stdio::null()),
        60,
    )
    .ok_or("pacman plan failed")?;
    require(exact_plan(plan.trim()), "plan")?;
    Ok(paths)
}
fn main_inner(args: &[String]) -> Result<()> {
    if args == ["--help"] || args == ["-h"] {
        println!("furros-drivers --repair-x11 [--check]\n{} · furros-drivers --repair-x11 --check\n{} · furros-drivers --repair-x11",msg("check"),msg("recover"));
        return Ok(());
    }
    require(args.is_empty() || args == ["--check"], "syntax")?;
    system()?;
    let v = installed()?;
    if v == versions(true) {
        println!("{}", msg("ok"));
        return Ok(());
    }
    for (k, v) in &v {
        println!("{k} {v}");
    }
    require(v == versions(false), "unknown")?;
    check_policy()?;
    println!("{}", msg("abi"));
    for (name, target, _, _) in ARCHIVE {
        println!("  {name}  {} -> {target}", v[name]);
    }
    if args == ["--check"] {
        return Ok(());
    }
    require(
        unsafe { libc::geteuid() } != 0
            && io::stdin().is_terminal()
            && io::stdout().is_terminal()
            && ["DISPLAY", "WAYLAND_DISPLAY"]
                .iter()
                .all(|v| env::var(v).unwrap_or_default().is_empty()),
        "tty",
    )?;
    println!("{}", msg("warning"));
    print!("{} [y/N] ", msg("prompt"));
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if !matches!(
        answer.trim().to_lowercase().as_str(),
        "y" | "yes" | "д" | "да"
    ) {
        println!("{}", msg("cancel"));
        return Ok(());
    }
    let dir = tempfile::Builder::new()
        .prefix("furros-x11-")
        .tempdir_in("/var/tmp")?;
    let paths = prepare(dir.path())?;
    require(installed()? == v, "changed")?;
    check_policy()?;
    if !command("/usr/bin/sudo")
        .args(["--", PACMAN, "-U", "--"])
        .args(paths)
        .status()?
        .success()
    {
        return Err("pacman failed".into());
    }
    require(installed()? == versions(true), "incomplete")?;
    read(PACMAN, &["-Dk"])?;
    println!(
        "{}\nsudo systemctl restart sddm\n{}",
        msg("done"),
        msg("advice")
    );
    Ok(())
}
fn main() {
    furros_system_tools::show_version!();
    if let Err(e) = main_inner(&env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("FurrOS X11 · {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guards() {
        for fs in ["overlay", "tmpfs", "ramfs", "squashfs", "erofs", "aufs", ""] {
            assert!(persistent("", fs, "rw").is_err())
        }
        assert!(persistent("systemd.volatile=overlay", "ext4", "rw").is_err());
        assert!(persistent("", "ext4", "ro,subvol=rw").is_err());
        assert!(persistent("", "btrfs", "rw,relatime").is_ok());
        assert!(policy_ok("PackageRequired PackageTrustedOnly"));
        assert!(!policy_ok(
            "PackageRequired PackageTrustedOnly PackageTrustAll"
        ));
        assert!(!policy_ok("PackageNever PackageTrustedOnly"));
    }
    #[test]
    fn exact() {
        let plan = ARCHIVE
            .iter()
            .map(|(k, v, _, _)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(exact_plan(&plan));
        assert!(!exact_plan(&format!("{plan}\nextra 1")));
        assert!(!exact_plan(&plan.replace("21.1.26-1", "26.1.0-4")));
    }
}
