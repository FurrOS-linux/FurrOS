use super::*;
use crate::{copy_new, digest};
use serde_json::json;
use std::process::Command;

struct Fixture(PathBuf);
impl Downloads for Fixture {
    fn fetch(&self, name: &str, dst: &Path, limit: u64) -> Result<()> {
        let path = self.0.join(name);
        ensure!(path.metadata()?.len() <= limit, "Bad test length");
        copy_new(&path, dst)
    }
}

fn release(channel: Channel, src: &Path) -> Release {
    let mut assets = Vec::new();
    for f in fs::read_dir(src).unwrap() {
        let path = f.unwrap().path();
        assets.push(Asset {
            name: path.file_name().unwrap().to_str().unwrap().to_owned(),
            size: path.metadata().unwrap().len(),
            state: "uploaded".into(),
            digest: format!("sha256:{}", digest(&path).unwrap()),
        });
    }
    Release {
        id: 41,
        tag_name: channel.tag(),
        draft: false,
        prerelease: channel == Channel::Beta5,
        assets,
    }
}

#[test]
fn embedded_certificates_are_checked_before_writing_a_new_keyring() {
    let dir = tempfile::tempdir().unwrap();
    let cert = dir.path().join("iso.gpg");
    let bad = include_bytes!("../../../../furros-iso-signing-public.asc");
    assert!(keyring_from(&cert, |_| Ok(bad.to_vec())).is_err());
    assert!(!cert.exists());
    mirror_keyring(&cert).unwrap();
    let original = fs::read(&cert).unwrap();
    assert!(!original.is_empty());
    assert!(mirror_keyring(&cert).is_err());
    assert_eq!(fs::read(&cert).unwrap(), original);
}

#[test]
fn does_not_follow_the_checkout_or_a_draft() {
    let channel = Channel::Stable;
    assert!(channel.metadata_url().ends_with("/releases/latest"));
    assert_eq!(Channel::Latest.metadata_url(), channel.metadata_url());
    assert_eq!(Channel::Latest.tag(), Channel::Beta5.tag());
    assert!(Channel::Beta5
        .metadata_url()
        .ends_with("/releases/tags/v1.0-beta5"));
    assert_eq!(channel.tag(), "v1.0-beta.4.7");
    assert_eq!(channel.images()[0], "furros-1.0-beta.4.7-x86_64.iso");
    let dir = tempfile::tempdir().unwrap();
    let src = Fixture(dir.path().to_owned());
    let trust = Trust::stable(dir.path());
    for (name, draft, rc) in [
        (channel.tag(), true, false),
        (channel.tag(), false, true),
        (format!("v{}", arch::BETA), false, false),
    ] {
        let r = Release {
            tag_name: name,
            draft,
            prerelease: rc,
            ..release(channel, dir.path())
        };
        let e = sync(channel, dir.path(), &src, r, &trust, true).unwrap_err();
        assert!(e.to_string().contains("Expected public stable"));
    }
    let channel = Channel::Beta5;
    for (name, draft, prerelease) in [
        (channel.tag(), true, true),
        (channel.tag(), true, false),
        (Channel::Stable.tag(), false, false),
        (Channel::Stable.tag(), false, true),
    ] {
        let r = Release {
            tag_name: name,
            draft,
            prerelease,
            ..release(channel, dir.path())
        };
        let e = sync(channel, dir.path(), &src, r, &trust, true).unwrap_err();
        assert!(e.to_string().contains("Expected public versioned release"));
    }
    let channel = Channel::Latest;
    for (name, draft, prerelease) in [
        (channel.tag(), true, false),
        (channel.tag(), false, true),
        (Channel::Stable.tag(), false, false),
        (format!("{}-rc1", channel.tag()), false, false),
    ] {
        let r = Release {
            tag_name: name,
            draft,
            prerelease,
            ..release(channel, dir.path())
        };
        let e = sync(channel, dir.path(), &src, r, &trust, true).unwrap_err();
        assert!(e.to_string().contains("Expected public latest release"));
    }
    assert!(dir.path().read_dir().unwrap().next().is_none());
}

#[test]
fn real_signatures_repeated_sync_and_incomplete_inputs() {
    check_signed_mirror(Channel::Stable);
}

#[test]
fn signed_beta5_requires_its_own_migrator_and_preserves_stable() {
    check_signed_mirror(Channel::Beta5);
}

#[test]
fn signed_latest_updates_both_download_indexes_and_the_versioned_pointer() {
    check_signed_mirror(Channel::Latest);
}

fn check_signed_mirror(channel: Channel) {
    use std::os::unix::fs::MetadataExt;
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let dir = folder(root, "source").unwrap();
    let mirror = folder(root, "mirror").unwrap();
    let keys = root.join("public.gpg");
    let gpg = || {
        let mut cmd = Command::new("gpg");
        cmd.args(["--no-options", "--batch", "--homedir"])
            .arg(root)
            .args(["--pinentry-mode", "loopback", "--passphrase", ""]);
        cmd
    };
    let run = |cmd: &mut Command| {
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    run(gpg().args([
        "--quick-generate-key",
        "Mirror QA <mirror@example.invalid>",
        "ed25519",
        "sign",
        "1d",
    ]));
    fs::write(&keys, run(gpg().arg("--export"))).unwrap();
    let report = String::from_utf8(run(gpg().args(["--with-colons", "--list-keys"]))).unwrap();
    let signer = report
        .lines()
        .find(|r| r.starts_with("fpr:"))
        .unwrap()
        .split(':')
        .nth(9)
        .unwrap();
    let trust = Trust {
        cert: &keys,
        media: signer,
        package: arch::SIGNER,
        step: 65536,
        min: 131072,
    };
    let [lite, offline] = channel.images();
    let beta = channel != Channel::Stable;
    let beta_installer = format!(
        "FurrOS-Downloader-beta5-{}.exe",
        include_str!("../../../../../src/downloader/VERSION.combined").trim()
    );
    let exe = if beta {
        beta_installer.as_str()
    } else {
        "FurrOS-Downloader-4.7-1.2.0.exe"
    };
    let migration = if beta {
        "FurrOS-Migrate-to-beta5.sh"
    } else {
        "FurrOS-Migrate-to-4.7.sh"
    };
    let names = [lite.as_str(), offline.as_str(), exe, migration];
    for (idx, name) in names.into_iter().enumerate() {
        let p = dir.join(name);
        let data = vec![idx as u8; 131072 + 2048 * idx];
        fs::write(&p, &data).unwrap();
        fs::write(
            dir.join(format!("{name}.sha256")),
            format!("{}  {name}\n", digest(&p).unwrap()),
        )
        .unwrap();
        run(gpg().arg("--detach-sign").arg(&p));
        if name.ends_with(".iso") {
            for (i, piece) in data.chunks(65536).enumerate() {
                fs::write(dir.join(format!("{name}.part{}", i + 1)), piece).unwrap();
            }
            fs::remove_file(p).unwrap();
        }
    }
    let seal = || {
        let files: BTreeMap<_, _> = release(channel, &dir)
            .assets
            .into_iter()
            .filter(|a| !a.name.starts_with(MANIFEST))
            .map(|a| (a.name, a.digest))
            .collect();
        let data = json!({"repository":REPO,"tag":channel.tag(),"release_id":41,"files":files});
        fs::write(dir.join(MANIFEST), serde_json::to_vec(&data).unwrap()).unwrap();
        run(gpg()
            .args(["--yes", "--detach-sign"])
            .arg(dir.join(MANIFEST)));
    };
    seal();
    let src = Fixture(dir.clone());
    let stable = mirror.join("iso-current.json");
    let pointer = if beta {
        mirror.join("iso").join(channel.tag()).join("current.json")
    } else {
        stable.clone()
    };
    let current = mirror.join("releases/current.json");
    let direct = mirror.join("releases").join(channel.tag());
    let call = || sync(channel, &mirror, &src, release(channel, &dir), &trust, true);
    let mut duplicate = release(channel, &dir);
    duplicate.assets.push(duplicate.assets[0].clone());
    assert!(sync(channel, &mirror, &src, duplicate, &trust, true).is_err());
    let mut foreign = release(channel, &dir);
    foreign.id += 1;
    assert!(sync(channel, &mirror, &src, foreign, &trust, false).is_err());
    assert!(sync(
        channel,
        &mirror,
        &src,
        release(channel, &dir),
        &Trust::stable(&keys),
        true
    )
    .is_err());
    assert!(!pointer.exists() && !current.exists());
    call().unwrap();
    let index = strict_json::object(&fs::read(&pointer).unwrap()).unwrap();
    assert_eq!(index["tag"], channel.tag());
    if channel == Channel::Beta5 {
        assert!(!stable.exists() && !current.exists());
        fs::write(&stable, b"stable").unwrap();
        fs::write(&current, b"still stable").unwrap();
        let mut promoted = release(channel, &dir);
        promoted.prerelease = false;
        sync(channel, &mirror, &src, promoted, &trust, true).unwrap();
        assert!(direct.join(exe).is_file());
        assert!(direct.join(migration).is_file());
        assert!(!direct.join("FurrOS-Migrate-to-4.7.sh").exists());
    } else {
        let head = strict_json::object(&fs::read(&current).unwrap()).unwrap();
        assert_eq!(head["version"], channel.version());
        assert_eq!(head["tag"], index["tag"]);
        assert_eq!(
            strict_json::object(&fs::read(&stable).unwrap()).unwrap(),
            index
        );
        assert_eq!(head["exe"], exe);
        assert_eq!(head["revision"], index["revision"]);
    }
    assert_eq!(index["images"][1]["parts"][2], format!("{offline}.part3"));
    let stored = mirror
        .join("iso")
        .join(channel.tag())
        .join(index["revision"].as_str().unwrap());
    for file in [&lite, &offline] {
        assert_eq!(
            direct.join(file).metadata().unwrap().ino(),
            stored.join(file).metadata().unwrap().ino()
        );
    }
    let updated = pointer.metadata().unwrap().ino();
    call().unwrap();
    assert_eq!(pointer.metadata().unwrap().ino(), updated);
    if channel == Channel::Beta5 {
        assert_eq!(fs::read(&stable).unwrap(), b"stable");
        assert_eq!(fs::read(&current).unwrap(), b"still stable");
    }
    fs::write(&pointer, "previous").unwrap();
    for name in [
        lite.clone(),
        format!("{offline}.part1"),
        exe.into(),
        format!("{exe}.sig"),
        format!("{migration}.sig"),
    ] {
        let p = direct.join(name);
        let mut old = fs::read(&p).unwrap();
        old[5] ^= 1;
        fs::write(&p, &old).unwrap();
        assert!(call().is_err());
        assert_eq!(fs::read(&pointer).unwrap(), b"previous");
        old[5] ^= 1;
        fs::write(&p, &old).unwrap();
    }
    let isolated = folder(root, "other").unwrap();
    fs::write(dir.join(format!("{exe}.sig")), b"incorrect").unwrap();
    seal();
    assert!(sync(
        channel,
        &isolated,
        &src,
        release(channel, &dir),
        &trust,
        true
    )
    .is_err());
    assert!(
        !isolated.join("iso-current.json").exists()
            && !isolated.join("releases/current.json").exists()
            && !isolated
                .join("iso")
                .join(channel.tag())
                .join("current.json")
                .exists()
    );
    fs::remove_file(dir.join(format!("{offline}.part1"))).unwrap();
    seal();
    assert!(sync(
        channel,
        &mirror,
        &src,
        release(channel, &dir),
        &trust,
        false
    )
    .is_err());
    assert_eq!(fs::read(&pointer).unwrap(), b"previous");
    run(Command::new("gpgconf")
        .arg("--homedir")
        .arg(root)
        .args(["--kill", "gpg-agent"]));
}
