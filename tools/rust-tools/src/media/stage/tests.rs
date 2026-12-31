use super::*;
#[cfg(target_os = "linux")]
use std::process::Command;

fn fixture(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    let sum = format!("{:x}  {name}\n", Sha256::digest(bytes));
    fs::write(p.with_extension("iso.sha256"), sum).unwrap();
    p
}

#[test]
fn build_names_match_each_reader() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    for prefix in ["furros", "furros-offline", "furros-ubuntu"] {
        for version in [arch::STABLE, arch::BETA, "1.0-beta.4.7-rc2", "1.0-beta.4.6"] {
            let name = format!("{prefix}-{version}-x86_64.iso");
            for size in [1, 4, 5, 8, 39, 40, 41] {
                let bytes = (0..size).collect::<Vec<u8>>();
                let p = fixture(root, &name, &bytes);
                let out = tempfile::tempdir().unwrap();
                split(&p, out.path(), 4, false).unwrap();
                let paths = parts(out.path(), &name, version == "1.0-beta.4.6").unwrap();
                assert_eq!(paths.len(), bytes.len().div_ceil(4));
                assert_eq!(
                    paths
                        .iter()
                        .flat_map(|x| fs::read(x).unwrap())
                        .collect::<Vec<u8>>(),
                    bytes
                );
                assert!(out.path().join(checksum_name(&name)).is_file());
                assert!(!out.path().join(format!("{name}.sig")).exists());
                assert!(split(&p, out.path(), 4, false).is_err());
            }
        }
    }
}

#[test]
fn bad_build_leaves_no_parts_or_overwrites() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let out = root.join("out");
    let empty = fixture(root, "empty.iso", b"");
    let first = fixture(root, "first.iso", b"hello");
    let second = fixture(root, "second.iso", b"hello");
    let mut cases = vec![
        vec![],
        vec![first.clone(), empty],
        vec![first.clone(), first.clone()],
    ];
    fs::write(&second, "world").unwrap();
    cases.push(vec![first.clone(), second]);
    let other = fixture(root, "other.iso", b"hello");
    fs::copy(
        first.with_extension("iso.sha256"),
        other.with_extension("iso.sha256"),
    )
    .unwrap();
    cases.push(vec![other]);
    for inputs in cases {
        assert!(build_parts(&out, &inputs).is_err());
        assert!(!out.exists());
    }
    for limit in [0, 1, 1 << 31] {
        let p = fixture(root, "too-many.iso", &[42; 1000]);
        assert!(split(&p, root, limit, false).is_err());
    }
    fs::create_dir(&out).unwrap();
    fs::write(out.join("keep"), "existing file").unwrap();
    assert!(build_parts(&out, &[first]).is_err());
    assert_eq!(
        fs::read_to_string(out.join("keep")).unwrap(),
        "existing file"
    );
}
#[test]
fn sample_at_boundary_and_large_offsets() {
    let d = tempfile::tempdir().unwrap();
    let mut v = super::super::Verified {
        files: Vec::new(),
        length: 3 * 32768,
        parts: Vec::new(),
        sha256: String::new(),
    };
    for i in 0..3 {
        let f = d.path().join(i.to_string());
        fs::write(&f, vec![i; 32768]).unwrap();
        v.files.push(f);
        v.parts.push(String::new());
    }
    // A duplicated first and second sample is invalid.
    assert!(v.samples(32768).is_err());
    v.length -= 2048;
    File::options()
        .write(true)
        .open(&v.files[2])
        .unwrap()
        .set_len(32768 - 2048)
        .unwrap();
    let samples = v.samples(32768).unwrap();
    for ((pos, hash), (start, byte)) in
        samples
            .into_iter()
            .zip([(32768, 1u8), (32768 - 4096, 0), (65536 - 4096, 1)])
    {
        assert_eq!(pos, start);
        assert_eq!(hash, format!("{:x}", Sha256::digest([byte; 4096])));
    }
    // Simulate 10 full-size files with sparse data, without reading gigabytes.
    let f = d.path().join("large");
    File::create(&f).unwrap().set_len(PART_BYTES).unwrap();
    v.files = vec![f; 10];
    v.parts = vec![String::new(); 10];
    v.length = 10 * PART_BYTES;
    let samples = v.samples(PART_BYTES).unwrap();
    assert!(samples[2].0 > u32::MAX as u64);
    assert_eq!(samples[2].0, 2 * v.length / 3);
}

// Run on Linux hosts with the same GnuPG tools used by the release pipeline.
#[cfg(target_os = "linux")]
#[test]
fn signed_round_trip_and_corruption() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let src = root.join("input");
    let keys = root.join("public.gpg");
    let dest = root.join("ready");
    let again = root.join("repacked");
    let bad = root.join("bad");
    let layout = Layout {
        step: 65536,
        min: 131072,
    };
    fs::create_dir(&src).unwrap();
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
        "Media QA <media@example.invalid>",
        "ed25519",
        "sign",
        "1d",
    ]));
    fs::write(&keys, run(gpg().arg("--export"))).unwrap();
    let report = String::from_utf8(run(gpg().args(["--with-colons", "--list-keys"]))).unwrap();
    let pin = report
        .lines()
        .find(|row| row.starts_with("fpr:"))
        .unwrap()
        .split(':')
        .nth(9)
        .unwrap();
    for (i, name) in images().unwrap().iter().enumerate() {
        let bytes: Vec<u8> = (0..(131072 + 2048 * i)).map(|j| (j + i) as u8).collect();
        let image = fixture(&src, name, &bytes);
        run(gpg().arg("--detach-sign").arg(&image));
    }
    run(Command::new("gpgconf")
        .arg("--homedir")
        .arg(root)
        .args(["--kill", "gpg-agent"]));
    stage(&src, &dest, false, &layout, &keys, pin).unwrap();
    let assets = dest.join("assets");
    stage(&assets, &again, true, &layout, &keys, pin).unwrap();
    let sums = fs::read_to_string(dest.join("SHA256SUMS")).unwrap();
    assert_eq!(sums, fs::read_to_string(again.join("SHA256SUMS")).unwrap());
    for line in sums.lines() {
        let (sha, name) = line.split_once("  ").unwrap();
        assert_eq!(digest(&dest.join(name)).unwrap(), sha);
    }
    assert!(stage(&assets, &bad, true, &layout, &keys, ISO_SIGNER).is_err());
    let names = images().unwrap();
    let p = assets.join(format!("{}.part1", names[0]));
    let saved = fs::read(&p).unwrap();
    fs::write(&p, vec![42; saved.len()]).unwrap();
    assert!(stage(&assets, &bad, true, &layout, &keys, pin).is_err());
    fs::write(&p, &saved[..saved.len() - 1]).unwrap();
    assert!(stage(&assets, &bad, true, &layout, &keys, pin).is_err());
    fs::write(&p, saved).unwrap();
    fs::write(assets.join("unrelated"), b"x").unwrap();
    assert!(stage(&assets, &bad, true, &layout, &keys, pin).is_err());
    fs::copy(src.join(&names[0]), src.join(&names[1])).unwrap();
    assert!(inventory(&src, false, &layout).is_err());
    assert!(!bad.exists());
}
