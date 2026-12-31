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

fn release(src: &Path) -> Release {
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
        tag_name: tag(),
        draft: false,
        prerelease: false,
        assets,
    }
}

#[test]
fn does_not_follow_the_checkout_or_a_draft() {
    assert_eq!(tag(), "v1.0-beta.4.7");
    assert_eq!(images()[0], "furros-1.0-beta.4.7-x86_64.iso");
    let dir = tempfile::tempdir().unwrap();
    let src = Fixture(dir.path().to_owned());
    let trust = Trust::stable(dir.path());
    for (name, draft, rc) in [
        (tag(), true, false),
        (tag(), false, true),
        (format!("v{}", arch::BETA), false, false),
    ] {
        let r = Release {
            tag_name: name,
            draft,
            prerelease: rc,
            ..release(dir.path())
        };
        let e = sync(dir.path(), &src, r, &trust, true).unwrap_err();
        assert!(e.to_string().contains("Expected public stable"));
    }
    assert!(dir.path().read_dir().unwrap().next().is_none());
}

#[test]
fn real_signatures_repeated_sync_and_incomplete_inputs() {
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
    let [lite, offline] = images();
    let exe = "FurrOS-Downloader-4.7-1.2.0.exe";
    let migration = "FurrOS-Migrate-to-4.7.sh";
    for (idx, name) in [lite.as_str(), offline.as_str(), exe, migration]
        .into_iter()
        .enumerate()
    {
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
        let files: BTreeMap<_, _> = release(&dir)
            .assets
            .into_iter()
            .filter(|a| !a.name.starts_with(MANIFEST))
            .map(|a| (a.name, a.digest))
            .collect();
        let data = json!({"repository":REPO,"tag":tag(),"release_id":41,"files":files});
        fs::write(dir.join(MANIFEST), serde_json::to_vec(&data).unwrap()).unwrap();
        run(gpg()
            .args(["--yes", "--detach-sign"])
            .arg(dir.join(MANIFEST)));
    };
    seal();
    let src = Fixture(dir.clone());
    let pointer = mirror.join("iso-current.json");
    let current = mirror.join("releases/current.json");
    let direct = mirror.join("releases").join(tag());
    let call = || sync(&mirror, &src, release(&dir), &trust, true);
    let mut duplicate = release(&dir);
    duplicate.assets.push(duplicate.assets[0].clone());
    assert!(sync(&mirror, &src, duplicate, &trust, true).is_err());
    let mut foreign = release(&dir);
    foreign.id += 1;
    assert!(sync(&mirror, &src, foreign, &trust, false).is_err());
    assert!(sync(&mirror, &src, release(&dir), &Trust::stable(&keys), true).is_err());
    assert!(!pointer.exists() && !current.exists());
    call().unwrap();
    let index = strict_json::object(&fs::read(&pointer).unwrap()).unwrap();
    let head = strict_json::object(&fs::read(&current).unwrap()).unwrap();
    assert_eq!(head["exe"], exe);
    assert_eq!(head["revision"], index["revision"]);
    assert_eq!(index["images"][1]["parts"][2], format!("{offline}.part3"));
    let stored = mirror
        .join("iso")
        .join(tag())
        .join(head["revision"].as_str().unwrap());
    for file in [&lite, &offline] {
        assert_eq!(
            direct.join(file).metadata().unwrap().ino(),
            stored.join(file).metadata().unwrap().ino()
        );
    }
    let updated = current.metadata().unwrap().ino();
    call().unwrap();
    assert_eq!(current.metadata().unwrap().ino(), updated);
    fs::write(&pointer, "previous").unwrap();
    for name in [
        lite.clone(),
        format!("{offline}.part1"),
        exe.into(),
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
    assert!(sync(&isolated, &src, release(&dir), &trust, true).is_err());
    assert!(
        !isolated.join("iso-current.json").exists()
            && !isolated.join("releases/current.json").exists()
    );
    fs::remove_file(dir.join(format!("{offline}.part1"))).unwrap();
    seal();
    assert!(sync(&mirror, &src, release(&dir), &trust, false).is_err());
    assert_eq!(fs::read(&pointer).unwrap(), b"previous");
    run(Command::new("gpgconf")
        .arg("--homedir")
        .arg(root)
        .args(["--kill", "gpg-agent"]));
}
