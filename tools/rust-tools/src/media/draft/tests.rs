use super::*;
fn metadata_for(path: &Path) -> Value {
    json!({"name":path.file_name().unwrap().to_str().unwrap(),"state":"uploaded","size":path.metadata().unwrap().len(),"digest":format!("sha256:{}",digest(path).unwrap())})
}

#[test]
#[ignore = "uses the temporary repositories and signer from tests/signed-repositories.sh"]
fn signed_draft() {
    let root = std::path::PathBuf::from(std::env::var("FURROS_TEST_REPOS").unwrap());
    assert_eq!(arch::version().unwrap(), arch::BETA);
    let primary = fs::read_to_string(root.join("lite/furros.fingerprint")).unwrap();
    let signer = primary.trim();
    let cert = root.join("qa.gpg");
    assert_ne!(signer, ISO_SIGNER);
    assert_ne!(signer, arch::SIGNER);
    let trust = Trust {
        cert: &cert,
        media: signer,
        package: signer,
        step: 65536,
        min: 131072,
    };
    super::super::stage::test_pair(&root.join("isos"), &root.join("rs-pair"), &cert, signer)
        .unwrap();
    let assets = root.join("assets");
    let input = root.join(format!("native/arch-inputs-{}.json", arch::BETA));
    let images = root.join(format!("original/images-{}.json", arch::BETA));
    let draft = inputs::read_manifest(&root.join("draft.json")).unwrap();
    let commit = "a".repeat(40);
    let exe = assets.join(plan().unwrap()["downloader_name"].as_str().unwrap());
    let exe_hash = digest(&exe).unwrap();
    let check = |sealed| trust.check(&assets, &input, &images, &exe_hash, sealed);
    let init = check(false).unwrap();
    let payload = seal(&init, &trust, &assets, &draft, &commit).unwrap();
    assert_eq!(payload, fs::read(root.join("reference.json")).unwrap());
    assert!(check(true).is_err());
    assert!(trust
        .check(&assets, &input, &images, &"0".repeat(64), false)
        .is_err());
    assert!(seal(&init, &trust, &assets, &draft, &"b".repeat(40)).is_err());
    for (field, val) in [
        ("prerelease", json!(false)),
        ("draft", json!(false)),
        ("id", json!(true)),
        ("tag_name", json!("v0")),
        ("url", json!("https://example.invalid")),
        ("name", json!("  ")),
        ("body", Value::Null),
    ] {
        let mut bad = draft.clone();
        bad[field] = val;
        assert!(seal(&init, &trust, &assets, &bad, &commit).is_err());
    }
    for (field, val) in [
        ("name", json!("old")),
        ("state", json!("new")),
        ("size", json!(1.2)),
        ("digest", json!("sha256:invalid")),
    ] {
        let mut bad = draft.clone();
        bad["assets"][0][field] = val;
        assert!(seal(&init, &trust, &assets, &bad, &commit).is_err());
    }
    let mut bad = draft.clone();
    bad["assets"].as_array_mut().unwrap().pop();
    assert!(seal(&init, &trust, &assets, &bad, &commit).is_err());
    let mut bad = draft.clone();
    bad["assets"]
        .as_array_mut()
        .unwrap()
        .push(draft["assets"][0].clone());
    assert!(seal(&init, &trust, &assets, &bad, &commit).is_err());

    let manifest = assets.join(MANIFEST);
    fs::write(&manifest, &payload).unwrap();
    assert!(Command::new("gpg")
        .args(["--batch", "--local-user", signer, "--detach-sign"])
        .arg(&manifest)
        .status()
        .unwrap()
        .success());
    assert!(check(false).is_err());
    let checked = check(true).unwrap();
    let mut signed = draft.clone();
    signed["assets"].as_array_mut().unwrap().extend([
        metadata_for(&manifest),
        metadata_for(&assets.join(format!("{MANIFEST}.sig"))),
    ]);
    assert_eq!(
        seal(&checked, &trust, &assets, &signed, &commit).unwrap(),
        payload
    );
    let mut bad = signed.clone();
    bad["body"] = json!("edited");
    assert!(seal(&checked, &trust, &assets, &bad, &commit).is_err());
    fs::write(assets.join("furros.db"), "extra file").unwrap();
    assert!(seal(&checked, &trust, &assets, &signed, &commit).is_err());
    assert!(check(true).is_err());
    fs::remove_file(assets.join("furros.db")).unwrap();
    fs::write(assets.join(format!("{MANIFEST}.sig")), "damaged").unwrap();
    let damaged = check(true).unwrap();
    assert!(seal(&damaged, &trust, &assets, &signed, &commit).is_err());
    fs::write(exe, "different bytes").unwrap();
    assert!(check(true).is_err());
}

#[test]
fn rejects_empty_and_inconsistent_assets() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("metadata");
    fs::write(&p, "").unwrap();
    assert!(inventory(d.path()).is_err());
    fs::write(&p, "one").unwrap();
    let a = inventory(d.path()).unwrap();
    fs::write(&p, "edited").unwrap();
    assert_ne!(a, inventory(d.path()).unwrap());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&p, d.path().join("alias")).unwrap();
        assert!(inventory(d.path()).is_err());
    }
}
