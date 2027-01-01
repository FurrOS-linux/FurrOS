//! Exclusive staging on two volumes. Never adopt arbitrary existing files.
//! Keep a verified previous pair until both copies and the final probe pass.
use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;

pub(super) fn present(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn plain(path: &Path, dir: bool) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        if dir { meta.is_dir() } else { meta.is_file() },
        "Unexpected file type"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Unexpected reparse point"
        );
    }
    Ok(())
}
#[cfg(windows)]
fn unique(file: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(info.nNumberOfLinks == 1, "Unexpected link count");
    Ok(())
}
#[cfg(unix)]
fn unique(file: &File) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    ensure!(file.metadata()?.nlink() == 1, "Unexpected link count");
    Ok(())
}

fn open(path: &Path) -> Result<File> {
    plain(path, false)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        opts.share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(path)?;
    plain(path, false)?;
    ensure!(
        file.metadata()?.is_file(),
        "Not an ordinary ISO or EFI file"
    );
    Ok(file)
}

fn single(root: &Path, name: &str) -> Result<File> {
    plain(root, true)?;
    let mut entries = fs::read_dir(root)?;
    ensure!(
        entries.next().context("Missing Live files")??.file_name() == name
            && entries.next().is_none(),
        "Unexpected folder contents"
    );
    // Only the two files under management must have exclusive names.
    // The verified read-only input may share storage with a download cache.
    let file = open(&root.join(name))?;
    unique(&file)?;
    Ok(file)
}

fn read_image(
    file: &mut File,
    size: u64,
    phase: Phase,
    report: &mut LiveProgress<'_>,
    mut consume: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    ensure!(
        size > 0 && file.metadata()?.len() == size,
        "Incorrect ISO length"
    );
    file.rewind()?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    report(phase, 0, size);
    let mut remaining = size;
    while remaining > 0 {
        let n = remaining.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        consume(&buf[..n])?;
        remaining -= n as u64;
        if remaining > 0 {
            report(phase, size - remaining, size);
        }
    }
    ensure!(
        file.read(&mut buf[..1])? == 0,
        "ISO grew during staging"
    );
    report(phase, size, size);
    Ok(())
}

fn digest(file: &mut File, size: u64, phase: Phase, report: &mut LiveProgress<'_>) -> Result<String> {
    let mut hash = Sha256::new();
    read_image(file, size, phase, report, |chunk| {
        hash.update(chunk);
        Ok(())
    })?;
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn available(root: &Path, pins: &Bundle) -> Result<bool> {
    if !present(root)? {
        return Ok(true);
    }
    let size = single(root, ISO_NAME)?.metadata()?.len();
    Ok(pins.hash(size).is_ok() || previous_images(size).next().is_some())
}

pub(super) struct Verified {
    // On Windows retain both read leases through the last disk check and
    // scheduling, including when reusing an existing staged pair.
    _image: File,
    _loader: File,
    size: u64,
    current: bool,
}

// Replacement only, in the isolated Beta 5 staging directory. A rebuild
// can change the ISO length, or retain it with a different digest. Neither
// case authorizes selecting a previous image or scheduling it for boot.
fn previous_images(size: u64) -> impl Iterator<Item = &'static str> {
    #[cfg(feature = "beta-pair")]
    const PREVIOUS: &[(u64, &str)] = &[
        (2_747_891_712, "4818383b186cf4c1f179be95aa6d24d898cf2afa65163b47d0a94553de6768f0"),
        (2_747_891_712, "cd6508d0109ca6575234977e88b010c4dce2c93debf08d5a39462d30f9a650c9"),
        (4_946_657_280, "18171ee31a09d9ace1bd6f73af1ef7f3ce2b9c7b05cec517eec408834523c884"),
        (4_946_853_888, "cf3b1d09572cfdcd3d43efdd26148a2b2816ca3984694c11fc429425b40227fc"),
        (2_951_806_976, "5c7a6a095575bade858e47c1c7b6d19699d4e474a2c64ae29d54011dc9b47664"),
        (2_951_872_512, "2326386110b29f6a2eb11be78feae92ae53bb79593672dd24e22d41f1537cddf"),
        (4_946_919_424, "2c3da3e67b7698da0d72838c422076376509e87abd55aaf44c9de9db680027ba"),
        (2_951_938_048, "59a91f7a9682d5e5812b6f45cbd7db4f274724980ca8a6078c66d2e17f4580a1"),
        (4_946_984_960, "29d1eabe3b7bec15070962df30fb902a7962e0900b25bff0b1d581a18d8c9208"),
        (2_951_872_512, "bbec8a492c4ae18a1ed7bac57e37a5477e2e364c7d73dd17b89b64dfecb4a3bf"),
        (4_946_984_960, "b3c30955147c7b1d4a4c05cb136cbeeda502a01bf3c5a3512e7f125a76bf46b0"),
        (2_951_872_512, "cdb0fc5863eac026b4673b7a76708a380677e7ba9575949e800f886ccac7b59c"),
        (4_946_984_960, "fc3a245e9bf9c2c49b70616480137a6ce03662a5675a7e68f21a58609b537a90"),
        (2_951_872_512, "066b7c108da2b5d87d02f13e4fd9804205a84be418a1990657dc64b6b9c7d653"),
        (4_946_984_960, "1c6f13e02d796cfea4a0bcdfd11a32e638404537678dbcfbaa2de6464cb0caa8"),
        (2_952_790_016, "b00bc9f63e37c778b1e819efe8930e71e743d1c66735428ec3b2626f8af38917"),
        (5_772_476_416, "353de809878d00edafb8d8862472dea2fadd3954e3b6fcd1580643d060894f72"),
        (2_755_313_664, "a4a9b97d1b3800209b1211b1d9c7d95d81b9383bc541f71783428f39863db0a9"),
        (5_877_872_640, "b0f0d96d36b790aac33383770576a4338c30031fe7a8247cbab786a20183fd4e"),
        (2_755_313_664, "193ce8e6578cd9882777b10ecadb36a99c2c34296361e9d9c47920486569aec9"),
        (5_877_872_640, "58d9ae4f6bee6fa01c4a50160807ff8385aeef4c72f7e6cc8a9b2fc096379ef3"),
    ];
    #[cfg(not(feature = "beta-pair"))]
    const PREVIOUS: &[(u64, &str)] = &[];
    PREVIOUS.iter().filter_map(move |&(len, hash)| (len == size).then_some(hash))
}

pub(super) fn verify(
    dest: &Destination,
    pins: &Bundle,
    required: Option<u64>,
    phase: Phase,
    report: &mut LiveProgress<'_>,
) -> Result<Verified> {
    let mut image = single(&dest.images, ISO_NAME)?;
    let size = image.metadata()?.len();
    if let Some(expected) = required {
        ensure!(size == expected, "Different Live edition");
    }
    let expected = pins.hash(size).ok();
    ensure!(
        expected.is_some() || (required.is_none() && previous_images(size).next().is_some()),
        "Not a pinned ISO length"
    );
    let mut loader = single(&dest.loaders, EFI_NAME)?;
    let want = pins.loader(dest.boot.windows)?;
    ensure!(
        loader.metadata()?.len() == want.len() as u64,
        "Incorrect Live loader length"
    );
    let mut bytes = vec![0; want.len()];
    loader.read_exact(&mut bytes)?;
    ensure!(bytes == want, "Unverified existing Live loader");
    let sha = digest(&mut image, size, phase, report)?;
    let current = expected == Some(sha.as_str());
    let replaceable = required.is_none() && previous_images(size).any(|old| old == sha);
    ensure!(current || replaceable, "Unverified existing Live files");
    Ok(Verified {
        _image: image,
        _loader: loader,
        size,
        current,
    })
}

#[derive(Default)]
struct Changes {
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    backups: Vec<(PathBuf, PathBuf)>,
}

impl Changes {
    fn preserve(&mut self, root: &Path) -> Result<()> {
        let dir = tempfile::Builder::new()
            .prefix("FurrOS.previous-")
            .tempdir_in(root.parent().context("Missing parent")?)?
            .keep();
        let old = dir.join("files");
        if let Err(e) = fs::rename(root, &old) {
            let _ = fs::remove_dir(dir);
            return Err(e.into());
        }
        self.backups.push((root.to_owned(), old));
        Ok(())
    }
    fn create(&mut self, dir: &Path) -> Result<()> {
        fs::create_dir(dir)?;
        self.dirs.push(dir.to_owned());
        plain(dir, true)
    }
    fn exclusive(&mut self, dir: &Path, name: &str) -> Result<File> {
        plain(dir, true)?;
        let path = dir.join(name);
        let file = File::create_new(&path)?;
        self.files.push(path);
        Ok(file)
    }
    fn rollback(&self) -> bool {
        let mut ok = true;
        for path in self.files.iter().rev() {
            if path.parent().is_none_or(|p| plain(p, true).is_err()) {
                ok = false;
                continue;
            }
            if let Err(e) = fs::remove_file(path) {
                ok &= e.kind() == io::ErrorKind::NotFound;
            }
        }
        for dir in self.dirs.iter().rev() {
            if let Err(e) = fs::remove_dir(dir) {
                ok &= e.kind() == io::ErrorKind::NotFound;
            }
        }
        for (root, old) in self.backups.iter().rev() {
            if present(root).unwrap_or(true) || fs::rename(old, root).is_err() {
                ok = false;
                continue;
            }
            ok &= fs::remove_dir(old.parent().unwrap()).is_ok();
        }
        ok
    }
    fn backup_pair(&self, target: &esp::Target) -> Destination {
        Destination {
            images: self.backups[0].1.clone(),
            loaders: self.backups[1].1.clone(),
            boot: target.clone(),
        }
    }
    fn finish(&self, dest: &Destination, pins: &Bundle, report: &mut LiveProgress<'_>) -> Result<()> {
        if self.backups.is_empty() {
            return Ok(());
        }
        let backup = self.backup_pair(&dest.boot);
        drop(verify(&backup, pins, None, Phase::CheckBackup, report)?);
        for (root, name) in [(&backup.images, ISO_NAME), (&backup.loaders, EFI_NAME)] {
            drop(single(root, name)?);
            fs::remove_file(root.join(name))?;
            fs::remove_dir(root)?;
            fs::remove_dir(root.parent().unwrap())?;
        }
        Ok(())
    }
}

/// A successful copy can still leave a backup if media went offline during
/// cleanup. Signal this separately without trying to remove the verified copy.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Staged {
    Ready,
    BackupRemains,
}

pub(super) fn prepare(
    src: &Path,
    size: u64,
    dest: &Destination,
    pins: &Bundle,
    recheck: impl Fn() -> Result<()>,
    report: &mut LiveProgress<'_>,
) -> Result<Staged> {
    let expected = pins.hash(size)?;
    let mut source = open(src)?;
    ensure!(
        digest(&mut source, size, Phase::CheckSource, report)? == expected,
        "Local ISO failed verification"
    );
    let loader = pins.loader(dest.boot.windows)?;
    let previous = present(&dest.images)?;
    ensure!(
        previous == present(&dest.loaders)?,
        "Incomplete previous pair"
    );
    if previous {
        let old = verify(dest, pins, None, Phase::CheckExisting, report)?;
        if old.current && old.size == size {
            report(Phase::RecheckSystem, 0, 0);
            recheck()?;
            return Ok(Staged::Ready);
        }
    }
    report(Phase::RecheckSystem, 0, 0);
    recheck()?;
    let mut txn = Changes::default();
    let result = (|| -> Result<()> {
        if previous {
            txn.preserve(&dest.images)?;
            txn.preserve(&dest.loaders)?;
        }
        txn.create(&dest.images)?;
        txn.create(&dest.loaders)?;
        {
            let mut iso = txn.exclusive(&dest.images, ISO_NAME)?;
            read_image(&mut source, size, Phase::CopyImage, report, |chunk| {
                iso.write_all(chunk)
            })?;
            report(Phase::FlushImage, 0, 0);
            iso.sync_all()?;
        }
        {
            report(Phase::WriteLoader, 0, 0);
            let mut file = txn.exclusive(&dest.loaders, EFI_NAME)?;
            file.write_all(&loader)?;
            file.sync_all()?;
        }
        let _pair = verify(dest, pins, Some(size), Phase::VerifyImage, report)?;
        report(Phase::RecheckSystem, 0, 0);
        recheck()
    })();
    if let Err(cause) = result {
        report(Phase::Rollback, 0, 0);
        if !txn.rollback() {
            return Err(recovery(cause, "Could not restore the previous Live files"));
        }
        return Err(cause);
    }
    Ok(if txn.finish(dest, pins, report).is_ok() {
        Staged::Ready
    } else {
        Staged::BackupRemains
    })
}
