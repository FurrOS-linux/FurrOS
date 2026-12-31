use furros_downloader::*;
use serde_json::json;
use std::{fs, sync::atomic::AtomicBool};
fn release(names: &[&str]) -> Release {
    serde_json::from_value(json!({"tag_name":"v1.0-beta.4.7","name":"Beta 4.7","assets":names.iter().map(|n|json!({"name":n,"size":10,"browser_download_url":"https://example.test/asset","state":"uploaded"})).collect::<Vec<_>>()})).unwrap()
}
#[test]
fn selects_normal_and_offline_without_sidecars() {
    let r = release(&[
        "furros-1.iso.part1",
        "furros-1.iso.part2",
        "furros-offline-1.iso.part1",
        "furros-offline-1.iso.sha256",
        "furros-ubuntu-1.0-beta.4.7-x86_64.iso.ubuntu.part1-of-1",
        "furros-ubuntu-1.0-beta.4.7-x86_64.iso.ubuntu.sha256",
    ]);
    let b = Build::from_release(&r, false).unwrap();
    assert_eq!(b.iso_name, "furros-1.iso");
    assert_eq!(b.size, 20);
    assert!(b.has_offline);
    assert_eq!(
        Build::from_release(&r, true).unwrap().iso_name,
        "furros-offline-1.iso"
    );
    assert_eq!(Build::ubuntu(&r, None).unwrap().base, "ubuntu");
}
#[test]
fn rejects_missing_or_duplicate_parts_and_invalid_paths() {
    for names in [
        &["foo.iso.part1", "foo.iso.part3"][..],
        &["foo.iso.part1", "foo.iso.part1"][..],
        &["../escape.iso"][..],
        &["foo.iso", "bar.iso"][..],
    ] {
        assert!(Build::from_release(&release(names), false).is_err());
    }
}
#[test]
fn checks_exact_hash_and_stopped_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a");
    fs::write(&path, b"abc").unwrap();
    assert_eq!(
        sha256_file(&path, &AtomicBool::new(false)).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(sha256_file(&path, &AtomicBool::new(true)).is_err());
    assert!(validate_hash("../not-a-hash").is_err());
}
#[test]
fn reuses_already_verified_local_iso_without_network() {
    let dir = tempfile::tempdir().unwrap();
    let r:Release=serde_json::from_value(json!({"tag_name":"v1.0-beta.4.7","assets":[{"name":"foo.iso","size":3,"browser_download_url":"https://invalid.invalid/asset"}]})).unwrap();
    let b = Build::from_release(&r, false).unwrap();
    let p = dir.path().join("foo.iso");
    fs::write(&p, b"abc").unwrap();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let http = Http::new(None).unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(
        Transfer {
            http: &http,
            stop: &stop
        }
        .run(&b, dir.path(), hash, false, |_, _, _| {})
        .unwrap(),
        p.canonicalize().unwrap()
    );
}
#[test]
fn validates_updates_without_running_binary() {
    let digest = format!("sha256:{}", "a".repeat(64));
    let name = update::asset_name("1.2.3", false);
    let good:Release=serde_json::from_value(json!({"tag_name":"downloader/v1.2.3","assets":[{"name":name,"size":42,"browser_download_url":format!("https://github.com/{}/releases/download/downloader/v1.2.3/{}",REPO,name),"state":"uploaded","digest":digest}]})).unwrap();
    let u = update::select(std::slice::from_ref(&good), "1.2.2", false)
        .unwrap()
        .unwrap();
    assert_eq!(u.version, "1.2.3");
    assert!(update::select(&[good.clone(), good], "1.2.2", false).is_err());
    let mut invalid = u;
    invalid.url = "https://example.test/a.exe".to_owned();
    assert!(update::validate(&invalid, "1.2.2", false).is_err());
}
#[test]
fn oem_classification_uses_board_fallback() {
    assert_eq!(boot::computer_from_oem(&json!({"manufacturer":"To be filled by O.E.M.","board_maker":"ASUS","board_model":"X"}),"uefi",Some(false)).family,"asus");
    assert_eq!(
        boot::computer_from_oem(
            &json!({"manufacturer":"Lenovo","model":"ThinkPad X1"}),
            "uefi",
            None
        )
        .family,
        "lenovo_think"
    );
    assert_eq!(boot::clean_oem(&json!("A\u{202e} B")), "A B");
}
#[test]
fn joins_verified_cache_without_network_and_keeps_parts() {
    let dir = tempfile::tempdir().unwrap();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let p1 = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";
    let p2 = "1e0bbd6c686ba050b8eb03ffeedc64fdc9d80947fce821abbe5d6dc8d252c5ac";
    let r:Release=serde_json::from_value(json!({"tag_name":"v1.0-beta.4.7","assets":[{"name":"foo.iso.part1","size":1,"browser_download_url":"https://invalid.invalid/asset","digest":format!("sha256:{p1}")},{"name":"foo.iso.part2","size":2,"browser_download_url":"https://invalid.invalid/asset","digest":format!("sha256:{p2}")}]})).unwrap();
    let b = Build::from_release(&r, false).unwrap();
    let cache = dir.path().join(".furros-downloads").join(hash);
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("foo.iso.part1"), b"a").unwrap();
    fs::write(cache.join("foo.iso.part2"), b"bc").unwrap();
    let http = Http::new(None).unwrap();
    let stop = AtomicBool::new(false);
    let result = Transfer {
        http: &http,
        stop: &stop,
    }
    .run(&b, dir.path(), hash, true, |_, _, _| {})
    .unwrap();
    assert_eq!(fs::read(result).unwrap(), b"abc");
    assert_eq!(fs::read(dir.path().join("foo.iso.part2")).unwrap(), b"bc");
}
