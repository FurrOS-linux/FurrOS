//! Signed repository validation for the 4.7 transition, independent of activation.
use super::*;
use std::fs::{symlink_metadata, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Transport and policy operations can be tested using private fixtures.
/// Implementations return errors on timeout, nonzero status, missing/invalid file.
pub trait Repo47 {
    fn obtain(&mut self, filename: &str, max_bytes: u64) -> Result<PathBuf>;
    fn verify(&mut self, signature: &Path, data: &Path) -> Result<()>;
    fn descriptions(&mut self, database: &Path) -> Result<String>;
    fn compare(&mut self, a: &str, b: &str) -> Result<Ordering>;
    fn sha256(&mut self, data: &Path) -> Result<String>;
    fn core_version(&mut self, package: &Path) -> Result<String>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct VerifiedRepo47 {
    pub database_digest: String,
    pub core_version: String,
}

/// A real verification pipeline, no package transaction or source mutation.
/// Checks the database signature before reading archive contents, then validates
/// every split entry and the actual hash, signature and release marker of core.
pub fn verify_target(repo: &mut impl Repo47, packages: &Packages) -> Result<VerifiedRepo47> {
    let db = repo.obtain("furros.db", 4 * 1024 * 1024)?;
    let signature = repo.obtain("furros.db.sig", 4 * 1024 * 1024)?;
    repo.verify(&signature, &db)?;
    let index = index_descriptions(&repo.descriptions(&db)?)?;
    let core = require_split(&index, None, |a, b| repo.compare(a, b))?;
    validate_planned_package_versions(&index, packages, |a, b| repo.compare(a, b))?;
    let filename = &core["%FILENAME%"];
    let archive = repo.obtain(filename, 32 * 1024 * 1024)?;
    require(
        repo.sha256(&archive)? == core["%SHA256SUM%"],
        "Хеш furros-core не совпал с подписанным индексом.",
    )?;
    let sig = repo.obtain(&format!("{filename}.sig"), 4 * 1024 * 1024)?;
    repo.verify(&sig, &archive)?;
    let version = repo.core_version(&archive)?;
    require(
        version == TARGET_47,
        "В подписанном пакете указана другая версия системы.",
    )?;
    Ok(VerifiedRepo47 {
        database_digest: repo.sha256(&db)?,
        core_version: version,
    })
}

/// Real read-only local repository verification. No fetching, installing, activation,
/// or extracting paths to the filesystem. Useful for release-workstation tests.
pub struct LocalRepo<'a> {
    pub folder: &'a Path,
    pub key: &'a Path,
}
fn require_name(filename: &str) -> Result<()> {
    require(
        !filename.is_empty()
            && filename != "."
            && filename != ".."
            && filename
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".+_@:-".contains(&b)),
        "Invalid repository filename",
    )
}
fn regular(path: &Path, max: u64) -> Result<()> {
    let m = symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    require(
        m.is_file() && m.len() <= max,
        format!("Expected bounded ordinary file {}", path.display()),
    )
}
fn command(program: &str, args: &[&std::ffi::OsStr], seconds: u32) -> Result<String> {
    let result = Command::new("/usr/bin/timeout")
        .arg(format!("{seconds}s"))
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(if program == "/usr/bin/gpgv" {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // The pinned repository's database is itself size-bounded; the output is still
    // capped because a tiny compressed archive can have a large uncompressed index.
    let mut child = result;
    let mut stdout = Vec::new();
    child
        .stdout
        .take()
        .ok_or("Missing stdout")?
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut stdout)
        .map_err(|e| e.to_string())?;
    if stdout.len() > 64 * 1024 * 1024 {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Command output exceeded limit".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    require(status.success(), format!("{program}: {status}"))?;
    String::from_utf8(stdout).map_err(|e| e.to_string())
}
impl Repo47 for LocalRepo<'_> {
    fn obtain(&mut self, filename: &str, max_bytes: u64) -> Result<PathBuf> {
        require_name(filename)?;
        let path = self.folder.join(filename);
        regular(&path, max_bytes)?;
        // Opening is limited to a regular local file, not a path in the archive.
        let _ = File::open(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }
    fn verify(&mut self, signature: &Path, data: &Path) -> Result<()> {
        regular(self.key, 4 * 1024 * 1024)?;
        let status = command(
            "/usr/bin/gpgv",
            &[
                "--status-fd".as_ref(),
                "1".as_ref(),
                "--keyring".as_ref(),
                self.key.as_os_str(),
                signature.as_os_str(),
                data.as_os_str(),
            ],
            20,
        )?;
        validate_signer(&status, SIGNER)
    }
    fn descriptions(&mut self, database: &Path) -> Result<String> {
        command(
            "/usr/bin/bsdtar",
            &["-xOf".as_ref(), database.as_os_str(), "*/desc".as_ref()],
            15,
        )
    }
    fn compare(&mut self, a: &str, b: &str) -> Result<Ordering> {
        let value = command("/usr/bin/vercmp", &[a.as_ref(), b.as_ref()], 10)?;
        match value.trim() {
            "-1" => Ok(Ordering::Less),
            "0" => Ok(Ordering::Equal),
            "1" => Ok(Ordering::Greater),
            _ => Err("Invalid vercmp response".into()),
        }
    }
    fn sha256(&mut self, data: &Path) -> Result<String> {
        let text = command(
            "/usr/bin/sha256sum",
            &["--".as_ref(), data.as_os_str()],
            120,
        )?;
        let hash = text.split_whitespace().next().unwrap_or("");
        require(digest_valid(hash), "Invalid SHA-256 response")?;
        Ok(hash.into())
    }
    fn core_version(&mut self, package: &Path) -> Result<String> {
        let marker = command(
            "/usr/bin/bsdtar",
            &[
                "-xOf".as_ref(),
                package.as_os_str(),
                "usr/share/furros/build-version".as_ref(),
            ],
            15,
        )?;
        require(marker.lines().count() == 1, "Invalid release marker")?;
        Ok(marker.trim_end_matches('\n').to_owned())
    }
}

#[cfg(target_os = "linux")]
mod online {
    use super::*;
    use furros_update_tools::checked;

    /// A private workspace is used for one mirror only. Filenames are either
    /// fixed below or read from a verified database by verify_target.
    struct Mirror<'a> {
        cache: LocalRepo<'a>,
        base: &'a str,
    }
    impl Repo47 for Mirror<'_> {
        fn obtain(&mut self, filename: &str, limit: u64) -> Result<PathBuf> {
            require_name(filename)?;
            let seconds = if limit > 4 * 1024 * 1024 { 120 } else { 25 };
            let dest = self.cache.folder.join(filename);
            checked(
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
                    "6",
                    "--max-time",
                    &seconds.to_string(),
                    "--max-filesize",
                    &limit.to_string(),
                    "-o",
                    dest.to_str().ok_or("Недопустимый путь")?,
                    "--",
                    &format!("{}/{filename}", self.base),
                ],
                seconds + 5,
            )
            .map_err(|e| e.to_string())?;
            self.cache.obtain(filename, limit)
        }
        fn verify(&mut self, signature: &Path, data: &Path) -> Result<()> {
            self.cache.verify(signature, data)
        }
        fn descriptions(&mut self, database: &Path) -> Result<String> {
            self.cache.descriptions(database)
        }
        fn compare(&mut self, a: &str, b: &str) -> Result<Ordering> {
            self.cache.compare(a, b)
        }
        fn sha256(&mut self, data: &Path) -> Result<String> {
            self.cache.sha256(data)
        }
        fn core_version(&mut self, package: &Path) -> Result<String> {
            self.cache.core_version(package)
        }
    }
    pub fn choose(packages: &Packages, key: &Path) -> Result<String> {
        let mut errors = Vec::new();
        for base in urls_47() {
            let tmp = tempfile::Builder::new()
                .prefix("furros-47-index-")
                .tempdir_in("/var/tmp")
                .map_err(|e| e.to_string())?;
            let mut repo = Mirror {
                cache: LocalRepo {
                    folder: tmp.path(),
                    key,
                },
                base: &base,
            };
            match verify_target(&mut repo, packages) {
                Ok(r) => {
                    println!("Подтверждена подпись 4.7 · {base} {}", r.database_digest);
                    return Ok(base);
                }
                Err(e) => errors.push(format!("{base} — {e}")),
            }
        }
        Err(format!(
            "Нет проверенного источника 4.7.\n{}",
            errors.join("\n")
        ))
    }
}
#[cfg(target_os = "linux")]
pub use online::choose;
