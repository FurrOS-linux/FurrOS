use furros_migration::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

fn arch(v: &str) -> String {
    format!("ID=furros\nID_LIKE=arch\nVERSION_ID=1.0-beta.{v}")
}

#[test]
fn routes_match_python_matrix() {
    for v in ["1", "1.1", "2", "3", "4", "4.1", "4.2"] {
        assert_eq!(
            stage_47(&arch(v), false, false, false).unwrap(),
            Stage::Legacy
        );
    }
    for v in ["4.2", "4.3", "4.3.2", "4.3.2.1", "4.5", "4.6"] {
        assert_eq!(stage_47(&arch(v), false, false, true).unwrap(), Stage::Arch);
    }
    assert_eq!(
        stage_47(&arch("4.3"), true, false, true).unwrap(),
        Stage::Legacy
    );
    assert_eq!(
        stage_47(&arch("4.3"), true, true, true).unwrap(),
        Stage::Arch
    );
    assert_eq!(
        stage_47(&arch("4.7"), false, false, false).unwrap(),
        Stage::Current
    );
    assert!(stage_47(&arch("4.3.2"), false, false, false).is_err());
    assert!(stage_47(&arch("4.8"), false, false, true).is_err());
    let beta = "ID=furros\nID_LIKE=arch\nVERSION_ID=1.0-beta5";
    for (journal, complete) in [(false, false), (true, false), (true, true)] {
        assert!(stage_46(beta, journal, complete, true).is_err());
        assert!(stage_47(beta, journal, complete, true).is_err());
    }
    assert_eq!(
        stage_47("ID=arch", true, false, false).unwrap(),
        Stage::Legacy
    );
    assert_eq!(
        stage_46(
            "ID=furros\nVERSION_ID=1.0\nBUILD_ID=\"rolling\"",
            false,
            false,
            false
        )
        .unwrap(),
        Stage::Legacy
    );
    let ub = "ID=furros\nID_LIKE=\"ubuntu debian\"\nVERSION_ID=26.04\nVERSION_CODENAME=resolute";
    assert!(stage_47(ub, false, false, false).is_err());
    assert_eq!(stage_46(ub, false, false, false).unwrap(), Stage::Ubuntu);
    assert_eq!(
        stage_46(
            &format!("{ub}\nFURROS_VERSION={TARGET_46}"),
            false,
            false,
            false
        )
        .unwrap(),
        Stage::Done
    );
    assert_eq!(
        stage_46(&arch("4.6"), true, true, true).unwrap(),
        Stage::Arch
    );
    for v in ["4.30", "1.0.", "5.0", "4.2.bad", "4.7"] {
        assert!(stage_46(&arch(v), false, false, false).is_err(), "{v}");
    }
}
#[test]
fn refuses_volatile_and_reboot_guards() {
    assert!(check_not_snapshot("quiet systemd.volatile=overlay private").is_err());
    assert!(check_not_snapshot("quiet systemd.volatile=overlays").is_ok());
    assert!(check_boot_guard("", &[]).is_err());
    assert!(check_boot_guard("boot1", &[(false, Some("boot1\n"))]).is_err());
    assert!(check_boot_guard("boot1", &[(true, None)]).is_err());
    assert!(check_boot_guard("boot2", &[(false, Some("boot1"))]).is_ok());
}
#[test]
fn tracks_nvidia_legacy() {
    assert_eq!(local_packages("furros-core 2\nnvidia-580xx-utils 580.196.11-1\nbash 5\nnvidia-580xx-utils-backup 1\nnvidia-580xx-utils\nnvidia-utils 600"),
        BTreeMap::from([("furros-core".into(),"2".into()),("nvidia-580xx-utils".into(),"580.196.11-1".into())]));
}
#[test]
fn signer_checks_fail_closed() {
    let v = format!("[GNUPG:] VALIDSIG {SIGNER} 2026-12-01 1 0 4 0 1 8 00 {SIGNER}");
    assert!(validate_signer(&v, SIGNER).is_ok());
    assert!(validate_signer(&format!("{v}\n{v}"), SIGNER).is_err());
    assert!(validate_signer(&format!("{v}\n[GNUPG:] REVKEYSIG"), SIGNER).is_err());
    assert!(validate_signer(&v, "bad").is_err());
    assert!(validate_signer("", SIGNER).is_err());
}
#[test]
fn validates_mirror_order_and_policy() {
    let policy = [
        "PackageRequired",
        "PackageTrustedOnly",
        "DatabaseRequired",
        "DatabaseTrustedOnly",
    ];
    let v = urls("arch", TARGET_46, "v1.0-beta.4.6-rc2").unwrap();
    assert!(validate_arch(&source_bytes("arch", &v), &v, &policy, "v1.0-beta.4.6-rc2").is_ok());
    assert!(validate_arch(
        &source_bytes("arch", &v),
        &v,
        &policy[..3],
        "v1.0-beta.4.6-rc2"
    )
    .is_err());
    let mut invalid = v.clone();
    invalid.push("https://furros.xyz/repo/x86_64".into());
    assert!(validate_arch(
        &source_bytes("arch", &invalid),
        &invalid,
        &policy,
        "v1.0-beta.4.6-rc2"
    )
    .is_err());
    for s in stock_early_lists() {
        assert!(validate_arch(&source_bytes("arch", &s), &s, &policy, "v1.0-beta.4.6-rc2").is_ok());
        let mut r = source_bytes("arch", &s);
        r.push(b'\n');
        assert!(validate_arch(&r, &s, &policy, "v1.0-beta.4.6-rc2").is_err());
    }
    for tag in [
        "v1.0-beta.4.6-rc0",
        "v1.0-beta.4.6-rc10000",
        "v1.0-beta.4.6-rc1/evil",
    ] {
        assert!(validate_preview_tag(tag).is_err());
    }
}
fn index() -> Index {
    SPLIT_PACKAGES
        .iter()
        .map(|name| {
            (
                name.to_string(),
                [
                    ("%NAME%".into(), name.to_string()),
                    ("%ARCH%".into(), "any".into()),
                    ("%VERSION%".into(), SPLIT_FLOOR.into()),
                    (
                        "%FILENAME%".into(),
                        format!("{name}-{SPLIT_FLOOR}-any.pkg.tar.zst"),
                    ),
                    ("%SHA256SUM%".into(), "b".repeat(64)),
                ]
                .into_iter()
                .collect(),
            )
        })
        .collect()
}
fn equal(_: &str, _: &str) -> Result<Ordering> {
    Ok(Ordering::Equal)
}
#[test]
fn strict_split_required() {
    let data = index();
    let mut assets: BTreeSet<String> = data
        .values()
        .flat_map(|f| [f["%FILENAME%"].clone(), f["%FILENAME%"].clone() + ".sig"])
        .collect();
    assert!(require_split(&data, Some(&assets), equal).is_ok());
    assets.remove(&(data["furros-report"]["%FILENAME%"].clone() + ".sig"));
    assert!(require_split(&data, Some(&assets), equal).is_err());
    for name in SPLIT_PACKAGES {
        let mut bad = data.clone();
        bad.remove(name);
        assert!(require_split(&bad, None, equal).is_err());
    }
    for (field, value) in [
        ("%SHA256SUM%", ""),
        ("%ARCH%", "aarch64"),
        ("%FILENAME%", "../x.pkg.tar.zst"),
    ] {
        let mut bad = data.clone();
        bad.get_mut("furros-core")
            .unwrap()
            .insert(field.into(), value.into());
        assert!(require_split(&bad, None, equal).is_err());
    }
    assert!(require_split(&data, None, |_, _| Ok(Ordering::Less)).is_err());
    assert!(
        validate_planned_package_versions(&data, &local_packages("furros-core 2"), |_, _| Ok(
            Ordering::Less
        ))
        .is_err()
    );
}
#[test]
fn rejects_duplicate_metadata_and_plan() {
    let text = "%FILENAME%\nf\n\n%NAME%\nfurros-core\n\n";
    assert_eq!(index_descriptions(text).unwrap().len(), 1);
    assert!(index_descriptions(&format!("{text}{text}")).is_err());
    assert!(index_descriptions(&format!("{text}%NAME%\nfurros-core\n\n")).is_err());
    let allowed = BTreeSet::from(["core".into(), "furros".into()]);
    assert!(parse_transaction("core/linux 1.0-1\nfurros/furros-branding 2.0-1", &allowed).is_ok());
    for s in [
        "",
        "core/linux x\nfurros/linux y",
        "other/linux 1",
        "core/linux bad /path",
    ] {
        assert!(parse_transaction(s, &allowed).is_err(), "{s}");
    }
}
#[test]
fn restoration_only_when_unchanged() {
    let before = local_packages("furros-core 1");
    assert!(should_restore_sources(&before, &before, "4.6", Some("4.6")));
    assert!(!should_restore_sources(
        &before,
        &local_packages("furros-core 2"),
        "4.6",
        Some("4.6")
    ));
    assert!(!should_restore_sources(
        &before,
        &before,
        "4.6",
        Some("4.7")
    ));
    assert!(!should_restore_sources(
        &Packages::new(),
        &Packages::new(),
        "4.6",
        Some("4.6")
    ));
}

use furros_migration::repository::{verify_target, Repo47};
use furros_migration::source_file::{atomic, backup_before_47, existing};
use std::path::{Path, PathBuf};

struct FixtureRepo {
    calls: Vec<String>,
    invalid_signature: bool,
    invalid_hash: bool,
    version: String,
}
impl FixtureRepo {
    fn new() -> Self {
        Self {
            calls: vec![],
            invalid_signature: false,
            invalid_hash: false,
            version: TARGET_47.into(),
        }
    }
}
impl Repo47 for FixtureRepo {
    fn obtain(&mut self, filename: &str, _: u64) -> Result<PathBuf> {
        self.calls.push(format!("obtain {filename}"));
        Ok(PathBuf::from(filename))
    }
    fn verify(&mut self, _: &Path, _: &Path) -> Result<()> {
        self.calls.push("verify".into());
        if self.invalid_signature {
            Err("signature".into())
        } else {
            Ok(())
        }
    }
    fn descriptions(&mut self, _: &Path) -> Result<String> {
        self.calls.push("descriptions".into());
        Ok(index()
            .values()
            .map(|f| {
                let first = format!("%FILENAME%\n{}\n\n", f["%FILENAME%"]);
                first
                    + &f.iter()
                        .filter(|(k, _)| *k != "%FILENAME%")
                        .map(|(k, v)| format!("{k}\n{v}\n\n"))
                        .collect::<String>()
            })
            .collect::<String>())
    }
    fn compare(&mut self, _: &str, _: &str) -> Result<Ordering> {
        Ok(Ordering::Equal)
    }
    fn sha256(&mut self, _: &Path) -> Result<String> {
        self.calls.push("hash".into());
        Ok(if self.invalid_hash { "0" } else { "b" }.repeat(64))
    }
    fn core_version(&mut self, _: &Path) -> Result<String> {
        self.calls.push("marker".into());
        Ok(self.version.clone())
    }
}
#[test]
fn signed_repository_pipeline_order() {
    let mut repo = FixtureRepo::new();
    assert_eq!(
        verify_target(&mut repo, &Packages::new())
            .unwrap()
            .core_version,
        TARGET_47
    );
    assert_eq!(
        &repo.calls[..4],
        [
            "obtain furros.db",
            "obtain furros.db.sig",
            "verify",
            "descriptions"
        ]
    );
    assert_eq!(repo.calls.iter().filter(|x| *x == "verify").count(), 2);
    let mut repo = FixtureRepo::new();
    repo.invalid_signature = true;
    assert!(verify_target(&mut repo, &Packages::new()).is_err());
    assert_eq!(
        repo.calls,
        ["obtain furros.db", "obtain furros.db.sig", "verify"]
    );
    let mut repo = FixtureRepo::new();
    repo.invalid_hash = true;
    assert!(verify_target(&mut repo, &Packages::new()).is_err());
    assert!(!repo.calls.iter().any(|c| c == "marker"));
    assert_eq!(repo.calls.iter().filter(|x| *x == "verify").count(), 1);
    let mut repo = FixtureRepo::new();
    repo.version = TARGET_46.into();
    assert!(verify_target(&mut repo, &Packages::new()).is_err());
}
#[test]
fn source_compare_and_swap_private_fixture() {
    let dir = std::env::temp_dir().join(format!("furros-migration-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("mirrorlist");
    let backup = dir.join("mirrorlist.before-47");
    atomic(&path, None, Some(b"original\n")).unwrap();
    assert_eq!(
        existing(&path).unwrap().as_deref(),
        Some(b"original\n".as_slice())
    );
    backup_before_47(&path, b"original\n", b"new\n").unwrap();
    atomic(&path, Some(b"original\n"), Some(b"new\n")).unwrap();
    assert_eq!(
        existing(&backup).unwrap().as_deref(),
        Some(b"original\n".as_slice())
    );
    backup_before_47(&path, b"new\n", b"new\n").unwrap();
    assert!(atomic(&path, Some(b"outdated\n"), None).is_err());
    assert!(backup_before_47(&path, b"new\n", b"custom\n").is_err());
    #[cfg(unix)]
    {
        let link = dir.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(existing(&link).is_err());
        assert!(atomic(&link, None, Some(b"unsafe")).is_err());
        std::fs::remove_file(link).unwrap();
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(backup).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
