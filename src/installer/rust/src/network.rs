//! Fetch one frozen pacman transaction. Low-RAM systems can download into
//! the mounted target only after all missing URLs pass a read-only probe.
mod progress;

use crate::{
    bootstrap::{capture, config, Base, Scratch},
    cache, json, manifest, mirrors, strings, transaction, Result, Value,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const CACHE: &str = "/tmp/furros-package-cache";
pub const STALE: &str = "mirror archive no longer available";

fn classify(text: &str) -> Option<&'static str> {
    if text.contains(":: Processing package changes") {
        return None;
    }
    if text.contains("failed to retrieve some files")
        || text.contains("failed to synchronize all databases")
    {
        if text
            .lines()
            .any(|line| line.contains(".pkg.tar.") && line.contains("returned error: 404"))
        {
            Some(STALE)
        } else {
            Some("download failed")
        }
    } else {
        None
    }
}
pub fn download(args: &[&str], chroot: bool, report: &mut impl Write) -> Result<()> {
    monitored(args, chroot, report, |_| {})
}
fn monitored<W: Write>(
    args: &[&str],
    chroot: bool,
    report: &mut W,
    mut tick: impl FnMut(&mut W),
) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    for attempt in 1..=3 {
        let mut cmd = if chroot {
            let mut cmd = Command::new("/usr/bin/arch-chroot");
            cmd.args([transaction::ROOT, "pacman"]);
            cmd
        } else {
            Command::new("/usr/bin/pacman")
        };
        cmd.env("LC_ALL", "C").stdin(Stdio::null()).args(args);
        // Keep both pacman pipes draining while the UI samples the cache.
        let result = std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            scope.spawn(move || {
                let _ = tx.send(cmd.output());
            });
            loop {
                match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                    Ok(result) => return result.map_err(|_| "cannot start pacman"),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => tick(report),
                    Err(_) => return Err("lost pacman process"),
                }
            }
        })?;
        if result.status.success() {
            return Ok(());
        }
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        eprintln!("{text}");
        let failure = classify(&text).ok_or("pacman transaction failed")?;
        if attempt == 3 {
            return Err(failure);
        }
        let _ = writeln!(report, "@@W Arch Linux · retry {}/3", attempt + 1);
    }
    Err("download failed")
}
pub fn prepare(multilib: bool, report: &mut impl Write) -> Result<()> {
    let _ = writeln!(report, "@@S prepare\n@@P 1.0 Arch Linux · NTP");
    let _ = capture("/usr/bin/timedatectl", &["set-ntp", "true"]);
    mirrors::rank(Path::new(mirrors::LIST), |n, _| {
        let _ = writeln!(report, "@@P 2.0 Checking Arch mirrors · {n}");
    })?;
    crate::session::keyring(|elapsed| {
        let _ = writeln!(report, "@@P 3.0 Arch Linux · {elapsed} s");
    })?;
    let conf = "/etc/pacman.conf";
    capture(
        "/usr/bin/sed",
        &[
            "-i",
            r"s/^#\?ParallelDownloads.*/ParallelDownloads = 2/;/^DisableDownloadTimeout/d",
            conf,
        ],
    )?;
    if multilib {
        capture("/usr/bin/sed", &["-i", r"/^#\[multilib\]/,+1 s/^#//", conf])?;
    }
    download(&["-Sy", "--noconfirm", "archlinux-keyring"], false, report)
}
fn free(path: &str) -> Result<u64> {
    capture("/usr/bin/df", &["-B1", "--output=avail", path])?
        .lines()
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .ok_or("unknown cache space")
}
fn reusable(cache_dir: &Path, files: &Value) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = cache_dir
            .symlink_metadata()
            .map_err(|_| "package cache not found")?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("unsafe cache directory");
        }
        populate(cache_dir, Path::new(crate::bootstrap::OFFLINE), files)?;
    }
    #[cfg(not(unix))]
    let _ = (cache_dir, files);
    Ok(())
}
#[cfg(unix)]
fn populate(cache_dir: &Path, offline: &Path, files: &Value) -> Result<()> {
    use std::os::unix::fs::symlink;
    let status = cache::check(&json!({"directory":cache_dir,"files":files,"offline":offline}))?;
    for name in strings(&status["invalid"])? {
        for file in [cache_dir.join(name), cache_dir.join(format!("{name}.sig"))] {
            match fs::remove_file(file) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err("cannot clear corrupt package"),
            }
        }
    }
    for name in strings(&status["reuse"])? {
        for file in [name.to_owned(), format!("{name}.sig")] {
            let target = cache_dir.join(&file);
            let source = offline.join(file);
            if source.is_file() && target.symlink_metadata().is_err() {
                symlink(source, target).map_err(|_| "cannot reuse ISO archive")?;
            }
        }
    }
    Ok(())
}
#[test]
#[cfg(target_os = "linux")]
fn cache_repair_preserves_the_original() {
    use sha2::{Digest, Sha256};
    let temp = Scratch::new(Path::new("/tmp")).unwrap();
    let cache = temp.0.join("cache");
    let iso = temp.0.join("iso");
    fs::create_dir(&cache).unwrap();
    fs::create_dir(&iso).unwrap();
    let file = "example-1-1-x86_64.pkg.tar.zst";
    let sig = format!("{file}.sig");
    let target = cache.join(file);
    let source = iso.join(file);
    let files = json!({(file):format!("{:x}",Sha256::digest(b"valid"))});
    let repair = || populate(&cache, &iso, &files).unwrap();
    fs::write(&target, "broken").unwrap();
    fs::write(cache.join(&sig), "stale").unwrap();
    repair();
    assert!(!target.exists() && !cache.join(&sig).exists());
    fs::write(&source, "valid").unwrap();
    fs::write(iso.join(&sig), "original").unwrap();
    fs::write(&target, "broken").unwrap();
    repair();
    assert_eq!(target.read_link().unwrap(), source);
    assert_eq!(fs::read(cache.join(&sig)).unwrap(), b"original");
    fs::write(&source, "wrong").unwrap();
    repair();
    assert!(target.symlink_metadata().is_err() && cache.join(&sig).symlink_metadata().is_err());
    assert_eq!(fs::read(&source).unwrap(), b"wrong");
    assert_eq!(fs::read(iso.join(&sig)).unwrap(), b"original");
    fs::write(&target, "valid").unwrap();
    fs::write(cache.join(&sig), "local").unwrap();
    repair();
    assert!(!target.is_symlink());
    assert_eq!(fs::read(cache.join(sig)).unwrap(), b"local");
}
pub struct Snapshot {
    pub work: Scratch,
    pub db: PathBuf,
    pub repo: PathBuf,
    pub multilib: bool,
    pub deferred: bool,
    pub target_cache_bytes: u64,
}
impl Snapshot {
    pub fn new(multilib: bool) -> Result<Self> {
        let work = Scratch::new(Path::new("/tmp"))?;
        let db = work.0.join("db");
        let repo = work.0.join("repo");
        fs::create_dir(&db)
            .and_then(|_| fs::create_dir(&repo))
            .map_err(|_| "cannot prepare package workspace")?;
        for name in ["core", "extra", "multilib"] {
            if name == "multilib" && !multilib {
                continue;
            }
            for suffix in [".db", ".db.sig"] {
                let file = format!("{name}{suffix}");
                let source = Path::new("/var/lib/pacman/sync").join(&file);
                if suffix == ".db.sig" && !source.is_file() {
                    continue;
                }
                fs::copy(source, repo.join(&file))
                    .map_err(|_| "cannot snapshot package database")?;
            }
        }
        let sync = db.join("sync");
        fs::create_dir(&sync).map_err(|_| "cannot prepare package databases")?;
        for row in fs::read_dir(&repo).map_err(|_| "cannot read repository snapshot")? {
            let row = row.map_err(|_| "invalid package database")?;
            fs::hard_link(row.path(), sync.join(row.file_name()))
                .map_err(|_| "cannot pin repository snapshot")?;
        }
        Ok(Self {
            work,
            db,
            repo,
            multilib,
            deferred: false,
            target_cache_bytes: 0,
        })
    }
    pub fn pacman(&self, args: &[&str], names: &[&str]) -> Result<String> {
        let path = self.db.to_str().ok_or("invalid database path")?;
        capture(
            "/usr/bin/pacman",
            &[&["--dbpath", path][..], args, names].concat(),
        )
    }
    pub fn checked_plan(&self, names: &[&str]) -> Result<String> {
        let raw = self.pacman(&crate::package_plan::ARGS, names)?;
        crate::package_plan::checked(&raw)
    }
    fn manifest(&self, cache: &str, fmt: &str, names: &[&str]) -> Result<Value> {
        Ok(json!(self.pacman(
            &[
                "--cachedir",
                cache,
                "-Sp",
                "--print-format",
                fmt,
                "--noconfirm"
            ],
            names
        )?))
    }
    pub fn fetch(
        &mut self,
        base: &mut Base,
        target: Option<&Value>,
        report: &mut impl Write,
        ask: &mut crate::extras::Questions,
    ) -> Result<()> {
        if self.deferred != target.is_some() {
            return Err("invalid package cache transition");
        }
        let tmp = if let Some(devices) = target {
            #[cfg(target_os = "linux")]
            transaction::check_mount(devices)?;
            #[cfg(not(target_os = "linux"))]
            let _ = devices;
            let dir = Scratch::new(Path::new(transaction::ROOT))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o755))
                    .map_err(|_| "cannot set target cache permissions")?;
            }
            Some(dir)
        } else {
            match fs::create_dir(CACHE) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(_) => return Err("cannot create package cache"),
            }
            None
        };
        let dir = tmp
            .as_ref()
            .map(|t| t.0.as_path())
            .unwrap_or(Path::new(CACHE));
        let cache = dir.to_str().ok_or("invalid archive path")?;
        let names = strings(&base.targets)?;
        let files = manifest::checksums(&self.manifest(cache, "FURROS-PACKAGE %f %h", &names)?)?;
        reusable(dir, &files)?;
        let plan = cache::mirrors(&self.manifest(cache, "FURROS-MIRROR %r %f %s", &names)?)?;
        let transfer = progress::Transfer::from_plan(&files, &plan)?;
        let bytes = transfer.bytes;
        let _ = writeln!(report, "@@S download");
        let mut peak_cache = 0;
        if defer_if_needed(bytes, free(cache)?, target.is_some(), || {
            let empty = Scratch::new(Path::new("/tmp"))?;
            let plan = cache::mirrors(&self.manifest(
                empty.0.to_str().unwrap(),
                "FURROS-MIRROR %r %f %s",
                &names,
            )?)?;
            // The target gets a fresh cache. A file in the Live RAM cache may
            // disappear or be unavailable there, so probe the entire transaction.
            peak_cache = progress::Transfer::from_plan(&files, &plan)?.bytes;
            mirrors::available(&plan, report)
        })? {
            self.target_cache_bytes = peak_cache.saturating_add(32 << 20);
            self.deferred = true;
            let _ = writeln!(
                report,
                "@@P 40.0 Arch Linux · verified package availability"
            );
            return Ok(());
        }
        let _ = writeln!(
            report,
            "@@P {} Arch Linux · {} MiB",
            if self.deferred { 45 } else { 10 },
            bytes.div_ceil(1 << 20)
        );
        let args = [
            "--dbpath",
            self.db.to_str().unwrap(),
            "--cachedir",
            cache,
            "-Sw",
            "--noconfirm",
        ];
        let (start, end) = if self.deferred {
            (45., 54.)
        } else {
            (10., 40.)
        };
        let started = std::time::Instant::now();
        let args = [&args[..], &names].concat();
        // Keep the same scratch directory and pinned package database across retries.
        fetch_archives(report, ask, target.is_some(), |report| {
            #[cfg(target_os = "linux")]
            if let Some(devices) = target {
                transaction::check_mount(devices)?;
            }
            monitored(&args, false, report, |out| {
                let (ready, received) = transfer.sample(dir);
                let fraction = if bytes == 0 {
                    1.0
                } else {
                    received as f64 / bytes as f64
                };
                let percent = start + (end - start) * fraction;
                let mib = if received == bytes {
                    received.div_ceil(1 << 20)
                } else {
                    received >> 20
                };
                let _ = writeln!(
                    out,
                    "@@P {percent:.1} Arch Linux · {mib}/{} MiB · {ready}/{} · {} s",
                    bytes.div_ceil(1 << 20),
                    transfer.packages,
                    started.elapsed().as_secs()
                );
            })
        })?;
        let _ = writeln!(
            report,
            "@@P {} Arch Linux · SHA256 / GPG",
            if self.deferred { 54 } else { 40 }
        );
        let conf = self.work.0.join("pacman-local.conf");
        fs::write(
            &conf,
            config(self.repo.to_str().unwrap(), cache, self.multilib)?,
        )
        .map_err(|_| "cannot pin local configuration")?;
        if cache::check(&json!({"directory":cache,"files":files}))?["invalid"] != json!([]) {
            return Err("missing or corrupt package after download");
        }
        self.pacman(
            &["--config", conf.to_str().unwrap(), "-Sw", "--noconfirm"],
            &names,
        )?;
        base.total = files.as_object().ok_or("invalid package list")?.len();
        base.target_cache = tmp;
        Ok(())
    }
}
fn fetch_archives<W: Write>(
    out: &mut W,
    ask: &mut crate::extras::Questions,
    on_target: bool,
    mut fetch: impl FnMut(&mut W) -> Result<()>,
) -> Result<()> {
    loop {
        match fetch(out) {
            Err("download failed") if on_target && ask.interactive => {
                ask.confirm_download(out, "retry", "Скачивание прервалось. Восстанови подключение и повтори загрузку без новой разметки.")?;
            }
            result => return result,
        }
    }
}

#[test]
fn retry_preserves_transaction_boundaries() {
    use crate::extras::Questions;
    let mut log = Vec::new();
    let mut answers = &b"retry\n"[..];
    let mut ask = Questions {
        interactive: true,
        input: &mut answers,
    };
    let mut attempts = 0;
    fetch_archives(&mut log, &mut ask, true, |_| {
        attempts += 1;
        if attempts == 1 {
            Err("download failed")
        } else {
            Ok(())
        }
    })
    .unwrap();
    assert_eq!(attempts, 2);
    assert!(String::from_utf8(log)
        .unwrap()
        .contains("\"action\":\"retry\""));
    for (on_target, interactive, error) in [
        (true, false, "download failed"),
        (false, true, "download failed"),
        (true, true, STALE),
        (true, true, "pacman transaction failed"),
        (true, true, "installation mount changed"),
    ] {
        let mut log = vec![];
        ask.interactive = interactive;
        assert_eq!(
            fetch_archives(&mut log, &mut ask, on_target, |_| Err(error)),
            Err(error)
        );
        assert!(log.is_empty());
    }
    for answer in ["skip\n", "abort\n", "", "retry\n"] {
        let mut input = answer.as_bytes();
        let mut ask = Questions {
            interactive: true,
            input: &mut input,
        };
        assert!(ask
            .confirm_download(&mut vec![], "continue", "test")
            .is_err());
    }
}

#[test]
fn retry_only_before_transaction() {
    let msg = "error: failed to retrieve some files\npkg.pkg.tar.zst returned error: 404";
    assert_eq!(classify(msg), Some(STALE));
    assert_eq!(
        classify(&format!(":: Processing package changes\n{msg}")),
        None
    );
    assert_eq!(classify("invalid signature"), None);
}

fn defer_if_needed(
    bytes: u64,
    free: u64,
    on_target: bool,
    verify: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    if bytes.saturating_add(32 << 20) <= free {
        return Ok(false);
    }
    if on_target {
        return Err("not enough space for packages on target");
    }
    verify()?;
    Ok(true)
}
#[test]
fn insufficient_ram_requires_availability_before_partition() {
    assert_eq!(
        defer_if_needed(96 << 20, 128 << 20, false, || panic!()),
        Ok(false)
    );
    assert_eq!(
        defer_if_needed(97 << 20, 128 << 20, false, || Ok(())),
        Ok(true)
    );
    assert_eq!(
        defer_if_needed(97 << 20, 128 << 20, false, || Err("missing")),
        Err("missing")
    );
    assert!(defer_if_needed(97 << 20, 128 << 20, true, || panic!()).is_err());
}

fn same_archives(hashes: &Value, mirrors: &Value) -> Result<()> {
    let files = hashes.as_object().ok_or("missing checksum manifest")?;
    let plan = mirrors.as_object().ok_or("missing availability manifest")?;
    if files.is_empty()
        || files.len() != plan.len()
        || files.keys().any(|name| !plan.contains_key(name))
    {
        return Err("package list changed before availability check");
    }
    Ok(())
}
#[test]
fn availability_must_cover_the_complete_transaction() {
    let files = json!({"linux":"a","firefox":"b"});
    assert!(same_archives(&files, &json!({"linux":1,"firefox":2})).is_ok());
    for bad in [
        json!({"linux":1}),
        json!({"linux":1,"vim":2}),
        json!({}),
        Value::Null,
    ] {
        assert!(same_archives(&files, &bad).is_err());
    }
}
