use super::schedule::Firmware;
use super::*;
use crate::{channel::Channel, nousb::assess};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn model(unit: u64) -> Value {
    json!({"guid":"{99998888-7777-6666-5555-444433332222}","volume":r"\\?\Volume{bbbbbbbb-1111-2222-3333-444444444444}\",
        "esp":"00112233-4455-6677-8899-AABBCCDDEEFF","unit":unit,"number":1,"offset":1048576,"size":104857600})
}
fn target() -> esp::Target {
    esp::decode(&serde_json::to_vec(&model(512)).unwrap())
        .unwrap()
        .1
}
#[test]
fn old_option_format_at_both_sector_sizes() {
    for (unit, sha) in [
        (
            512,
            "f5c1519c7880f02f3a932ec8df87063929bf74eed73cf0863dc3b3f6b46fcaf2",
        ),
        (
            4096,
            "1d86223c9518d632e2692fca74b3837ecc6f7bd1f6b7eb5ce33381eda6c41718",
        ),
    ] {
        let (volume, disk) = esp::decode(&serde_json::to_vec(&model(unit)).unwrap()).unwrap();
        assert_eq!(volume.to_string(), "bbbbbbbb-1111-2222-3333-444444444444");
        assert_eq!(
            disk.windows.to_string(),
            "99998888-7777-6666-5555-444433332222"
        );
        assert_eq!(hash(&disk.option_in("FurrOS-Live")), sha);
        if cfg!(feature = "beta-pair") {
            let path: Vec<u8> = r"\EFI\FurrOS-Beta\live.efi".encode_utf16()
                .flat_map(u16::to_le_bytes).collect();
            assert!(disk.option().windows(path.len()).any(|p| p == path));
            assert_ne!(hash(&disk.option()), sha);
        } else {
            assert_eq!(hash(&disk.option()), sha);
        }
    }
}
#[test]
fn invalid_volume_is_not_an_option() {
    for (key, value) in [
        ("volume", json!(r"C:\")),
        ("number", json!(0)),
        ("unit", json!(8192)),
        ("offset", json!(1048577)),
        ("size", json!(u64::MAX - 4095)),
        ("offset", json!(0)),
        ("esp", json!("00000000-0000-0000-0000-000000000000")),
        ("esp", model(512)["guid"].clone()),
        ("guid", json!("12-34")),
        ("number", json!(true)),
        (
            "volume",
            json!(r"\\?\Volume{bbbbbbbb-1111-2222-3333-444444444444}\EFI\"),
        ),
    ] {
        let mut v = model(4096);
        v[key] = value;
        assert!(
            esp::decode(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{key}"
        );
    }
}
#[test]
fn preview_does_not_authorize_unmeasured_changes() {
    let mut m: Value = serde_json::from_str(include_str!("../nousb/example.json")).unwrap();
    let check = |m: &Value| assess(m, Some(3000000000));
    m["disks"][0]["largest_free"] = json!(0);
    assert!(allowed(&check(&m), false, || panic!()));
    m["encryption"] = Value::Null;
    assert!(allowed(&check(&m), true, || panic!()));
    assert!(!allowed(&check(&m), false, || false));
    assert!(allowed(&check(&m), false, || true));
    m["secure_boot"] = Value::Null;
    assert!(!allowed(&check(&m), false, || panic!()));
    assert!(allowed(&check(&m), true, || panic!()));
    m["elevated"] = json!(true);
    assert!(!allowed(&check(&m), true, || panic!()));
    m["secure_boot"] = json!(true);
    assert!(!allowed(&check(&m), true, || panic!()));
}

#[derive(Default)]
struct Memory {
    order: Vec<u8>,
    current: Option<u16>,
    next: Option<u16>,
    protected: bool,
    entries: BTreeMap<u16, Vec<u8>>,
    actions: Vec<String>,
    ignore_delete: bool,
    change_order: bool,
    replace_choice: bool,
    no_new_entry: bool,
    no_next: bool,
    changed_current: bool,
}
impl Firmware for Memory {
    fn order(&self) -> Result<Vec<u8>> {
        Ok(self.order.clone())
    }
    fn current(&self) -> Result<Option<u16>> {
        Ok(self.current)
    }
    fn next(&self) -> Result<Option<u16>> {
        Ok(self.next)
    }
    fn secure_boot_off(&self) -> Result<bool> {
        Ok(!self.protected)
    }
    fn entry(&self, slot: u16) -> Result<Option<Vec<u8>>> {
        Ok(self.entries.get(&slot).cloned())
    }
    fn set_entry(&mut self, slot: u16, data: Option<&[u8]>) -> Result<()> {
        self.actions
            .push(format!("Boot{slot:04X} {}", data.is_some()));
        if let Some(data) = data {
            if !self.no_new_entry {
                self.entries.insert(slot, data.to_vec());
            }
            if self.changed_current {
                self.current = Some(slot);
            }
        } else if !self.ignore_delete {
            self.entries.remove(&slot);
        }
        Ok(())
    }
    fn set_next(&mut self, slot: Option<u16>) -> Result<()> {
        self.actions.push(format!("BootNext {}", slot.is_some()));
        if (slot.is_some() && !self.no_next) || (slot.is_none() && !self.ignore_delete) {
            self.next = slot;
        }
        if slot.is_some() && self.change_order {
            self.order.extend([9, 0]);
        }
        if self.replace_choice {
            self.next = Some(0xff01);
        }
        Ok(())
    }
}
fn firmware() -> Memory {
    Memory {
        order: vec![0, 0xf4],
        current: Some(0xf403),
        entries: BTreeMap::from([(0xf401, b"other".to_vec())]),
        ..Memory::default()
    }
}
#[test]
fn schedules_one_time_and_reuses_an_identical_entry() {
    let mut fw = firmware();
    let target = target();
    let calls = Cell::new(0);
    schedule::restart(&mut fw, &target, || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(fw.order, [0, 0xf4]);
    assert_eq!(fw.next, Some(0xf402));
    assert_eq!(fw.entries[&0xf401], b"other");
    assert_eq!(fw.entries[&0xf402], target.option());
    assert_eq!(fw.actions.len(), 2);
    fw.next = None;
    fw.actions.clear();
    fw.entries.remove(&0xf401);
    schedule::restart(&mut fw, &target, || Ok(())).unwrap();
    assert_eq!(fw.next, Some(0xf402));
    assert_eq!(fw.actions, ["BootNext true"]);
}
#[test]
fn existing_selection_or_unusable_policy_means_no_writes() {
    for i in 0..5 {
        let mut fw = firmware();
        match i {
            0 => fw.next = Some(0),
            1 => fw.protected = true,
            2 => fw.order.clear(),
            3 => fw.order.push(0),
            _ => fw.order = (0xf400u16..=0xf40f).flat_map(u16::to_le_bytes).collect(),
        }
        assert!(schedule::restart(&mut fw, &target(), || panic!()).is_err());
        assert!(fw.actions.is_empty());
    }
}

#[test]
fn rollback_owned_changes_and_report_incomplete_recovery() {
    for existing in [false, true] {
        let mut fw = firmware();
        if existing {
            fw.entries.insert(0xf407, target().option());
        }
        let before = fw.entries.clone();
        let err =
            schedule::restart(&mut fw, &target(), || Err(anyhow!("restart denied"))).unwrap_err();
        assert!(err.downcast_ref::<RecoveryIncomplete>().is_none());
        assert_eq!(fw.entries, before);
        assert_eq!(fw.next, None);
    }
    for i in 0..6 {
        let mut fw = firmware();
        match i {
            0 => fw.ignore_delete = true,
            1 => fw.change_order = true,
            2 => fw.replace_choice = true,
            3 => fw.no_new_entry = true,
            4 => fw.no_next = true,
            _ => fw.changed_current = true,
        }
        let err = schedule::restart(&mut fw, &target(), || {
            assert_eq!(i, 0);
            Err(anyhow!("restart denied"))
        })
        .unwrap_err();
        let manual = matches!(i, 0 | 1 | 5);
        assert_eq!(err.downcast_ref::<RecoveryIncomplete>().is_some(), manual);
        assert_eq!(fw.entries.contains_key(&0xf402), manual);
        assert_eq!(fw.entries[&0xf401], b"other");
        assert_eq!(
            fw.next,
            match i {
                0 => Some(0xf402),
                2 => Some(0xff01),
                _ => None,
            }
        );
    }
}

#[test]
#[ignore = "uses the verified external Arch desktop template"]
fn reviewed_template_matches_desktop_reference() {
    let template = fs::read(std::env::var_os("FURROS_DL_EFI").unwrap()).unwrap();
    let input = include_bytes!("../../../../../tools/images-1.0-beta.4.7.json");
    let channel = Channel::from_manifest("1.0-beta.4.7", input).unwrap();
    let bundle = Bundle::reviewed(&channel, &template).unwrap();
    let bytes = bundle.loader(target().windows).unwrap();
    assert_eq!(
        hash(&bytes),
        "1b3b4d7f9d01e2a7598bbabc51550394f1ca47eeb511f9c88745d2a6b7fedab3"
    );
    let mut broken = template;
    broken[1024] ^= 1;
    assert!(Bundle::reviewed(&channel, &broken).is_err());
}
fn temp_dest(root: &std::path::Path) -> Destination {
    Destination {
        images: root.join("Images"),
        loaders: root.join("ESP"),
        boot: target(),
    }
}
const SMALL: &[u8] = b"small";
const BIG: &[u8] = b"longer";
const TEMPLATE: &[u8] =
    b"11111111-2222-3333-4444-555555555555 copytoram=y furros_keep_windows=$fid";

fn quiet(_: Phase, _: u64, _: u64) {}

fn verify_pair(dest: &Destination, pins: &Bundle, size: Option<u64>) -> Result<stage::Verified> {
    stage::verify(dest, pins, size, Phase::VerifyImage, &mut quiet)
}

#[test]
fn live_reports_real_byte_counts_for_copy_verification_and_reuse() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dest = temp_dest(dir.path());
    let source = dir.path().join("input.iso");
    let bytes = vec![37; 4 * 1024 * 1024 + 19];
    let len = bytes.len() as u64;
    let digest = hash(&bytes);
    let bundle = Bundle { pins: vec![(len, &digest)], template: TEMPLATE };
    fs::write(&source, &bytes)?;
    for reused in [false, true] {
        let mut events = Vec::new();
        let result = stage::prepare(
            &source, len, &dest, &bundle, || Ok(()),
            &mut |phase, done, total| events.push((phase, done, total)),
        )?;
        assert_eq!(result, stage::Staged::Ready);
        for phase in [Phase::CheckSource, Phase::CopyImage, Phase::VerifyImage, Phase::CheckExisting] {
            let counts: Vec<_> = events.iter().filter(|e| e.0 == phase).map(|e| (e.1, e.2)).collect();
            if phase == Phase::CheckSource || (phase == Phase::CheckExisting) == reused {
                assert_eq!(counts, [(0, len), (len - 19, len), (len, len)]);
            } else {
                assert!(counts.is_empty());
            }
        }
        assert_eq!(events.last(), Some(&(Phase::RecheckSystem, 0, 0)));
        assert_eq!(events.contains(&(Phase::WriteLoader, 0, 0)), !reused);
        assert_eq!(events.contains(&(Phase::FlushImage, 0, 0)), !reused);
    }
    Ok(())
}

#[test]
fn fresh_reuse_replace_and_rollback_on_changed_machine() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dest = temp_dest(dir.path());
    let source = dir.path().join("input.iso");
    let h1 = hash(SMALL);
    let h2 = hash(BIG);
    let bundle = Bundle {
        pins: vec![(5, &h1), (6, &h2)],
        template: TEMPLATE,
    };
    let copy = |bytes: &[u8], fail: bool| -> Result<stage::Staged> {
        fs::write(&source, bytes)?;
        let calls = Cell::new(0);
        stage::prepare(&source, bytes.len() as u64, &dest, &bundle, || {
            calls.set(calls.get() + 1);
            ensure!(!fail || calls.get() < 2, "final identity changed");
            Ok(())
        }, &mut quiet)
    };
    assert!(stage::available(&dest.images, &bundle)?);
    assert!(copy(b"wrong", false).is_err());
    assert!(copy(SMALL, true).is_err());
    assert!(!dest.images.exists() && !dest.loaders.exists());
    assert_eq!(copy(SMALL, false)?, stage::Staged::Ready);
    assert!(stage::available(&dest.images, &bundle)?);
    assert_eq!(copy(SMALL, false)?, stage::Staged::Ready);
    assert!(copy(BIG, true).is_err());
    drop(verify_pair(&dest, &bundle, Some(5))?);
    assert_eq!(fs::read(dest.images.join(ISO_NAME))?, SMALL);
    assert_eq!(copy(BIG, false)?, stage::Staged::Ready);
    assert_eq!(fs::read(dest.images.join(ISO_NAME))?, BIG);
    assert!(verify_pair(&dest, &bundle, Some(5)).is_err());
    drop(verify_pair(&dest, &bundle, Some(6))?);
    assert_eq!(fs::read_dir(dir.path())?.count(), 3);
    Ok(())
}
#[test]
fn never_touch_an_unknown_pair_or_adopt_extra_content() -> Result<()> {
    for i in 0..6 {
        let dir = tempfile::tempdir()?;
        let dest = temp_dest(dir.path());
        let source = dir.path().join("input.iso");
        fs::write(&source, SMALL)?;
        let h1 = hash(SMALL);
        let bundle = Bundle {
            pins: vec![(5, &h1)],
            template: TEMPLATE,
        };
        fs::create_dir(&dest.loaders)?;
        let efi = dest.loaders.join(EFI_NAME);
        let iso = dest.images.join(ISO_NAME);
        fs::write(&efi, bundle.loader(dest.boot.windows)?)?;
        if i != 0 {
            fs::create_dir(&dest.images)?;
            fs::write(&iso, SMALL)?;
        }
        match i {
            0 => {}
            1 => fs::write(&efi, b"unexpected")?,
            2 => fs::write(&iso, b"other")?,
            3 => fs::write(dest.loaders.join("more"), b"important")?,
            4 => fs::hard_link(&iso, dir.path().join("foreign"))?,
            _ => fs::write(dest.images.join("more"), b"important")?,
        }
        let old = fs::read(&efi)?;
        let old_iso = fs::read(&iso).ok();
        assert!(stage::prepare(&source, 5, &dest, &bundle, || panic!(), &mut quiet).is_err());
        assert_eq!(fs::read(&efi)?, old);
        assert_eq!(fs::read(&iso).ok(), old_iso);
    }
    Ok(())
}
#[test]
fn rollback_preserves_foreign_file_and_flags_manual_recovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dest = temp_dest(dir.path());
    let source = dir.path().join("input.iso");
    let other = dest.loaders.join("other");
    fs::write(&source, SMALL)?;
    let h1 = hash(SMALL);
    let bundle = Bundle {
        pins: vec![(5, &h1)],
        template: TEMPLATE,
    };
    let err = stage::prepare(&source, 5, &dest, &bundle, || {
        if dest.images.exists() {
            fs::write(&other, b"other")?;
            anyhow::bail!("drive layout changed");
        }
        Ok(())
    }, &mut quiet)
    .unwrap_err();
    assert!(err.downcast_ref::<RecoveryIncomplete>().is_some());
    assert_eq!(fs::read(other)?, b"other");
    assert!(!dest.images.exists() && !dest.loaders.join(EFI_NAME).exists());
    Ok(())
}

#[test]
#[ignore = "reads an original release ISO and stages a copy in a temporary directory"]
fn full_desktop_pair_in_temp_only() -> Result<()> {
    let template = fs::read(std::env::var_os("FURROS_DL_EFI").context("FURROS_DL_EFI")?)?;
    let input = include_bytes!("../../../../../tools/images-1.0-beta.4.7.json");
    let channel = Channel::from_manifest("1.0-beta.4.7", input)?;
    let bundle = Bundle::reviewed(&channel, &template)?;
    let path = PathBuf::from(std::env::var_os("FURROS_DL_TEST_ISO").context("FURROS_DL_TEST_ISO")?);
    let len = path.metadata()?.len();
    let dir = tempfile::tempdir()?;
    let dest = temp_dest(dir.path());
    let probes = Cell::new(0);
    assert_eq!(
        stage::prepare(&path, len, &dest, &bundle, || {
            probes.set(probes.get() + 1);
            Ok(())
        }, &mut quiet)?,
        stage::Staged::Ready
    );
    assert_eq!(probes.get(), 2);
    assert_eq!(fs::metadata(dest.images.join(ISO_NAME))?.len(), len);
    assert_eq!(
        hash(&fs::read(dest.loaders.join(EFI_NAME))?),
        "1b3b4d7f9d01e2a7598bbabc51550394f1ca47eeb511f9c88745d2a6b7fedab3"
    );
    println!(
        "Verified {len} bytes against {} with two condition checks",
        bundle.hash(len)?
    );
    dir.close()?;
    Ok(())
}

#[cfg(feature = "beta-pair")]
fn isolated_pair() -> Result<Bundle<'static>> {
    // Exercise the same embedded inputs as the elevated installer without
    // opening the host system partition or firmware.
    static CHANNEL: std::sync::OnceLock<Channel> = std::sync::OnceLock::new();
    let channel = CHANNEL.get_or_init(|| crate::channel::bundled().unwrap());
    assert_eq!(channel.tag(), "v1.0-beta5");
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/arch.efi"));
    Bundle::reviewed(channel, bytes)
}

#[test]
#[cfg(feature = "beta-pair")]
fn full_kit_uses_separate_boot_files_and_the_new_iso_path() -> Result<()> {
    let bundle = isolated_pair()?;
    let loader = bundle.loader(target().windows)?;
    assert_eq!(hash(&loader), "eb47ac12aef6c6561e3a196c15832c33c89345218a8e60dad66e239c04a743fd");
    let cfg = String::from_utf8_lossy(&loader);
    assert_eq!(cfg.matches("FurrOS-Beta5/live.iso").count(), 3);
    assert!(cfg.contains("img_loop=FurrOS-Beta5/live.iso copytoram=y"));
    assert!(cfg.contains("/EFI/FurrOS-Beta"));
    assert!(!cfg.contains("FurrOS/live.iso"));
    assert!(!cfg.contains("furros_keep_windows="));
    assert_ne!(EFI_DIR, "FurrOS-Live");
    let mut broken = bundle.template.to_vec();
    broken[2048] ^= 1;
    assert!(Bundle::reviewed(&crate::channel::bundled()?, &broken).is_err());
    Ok(())
}

#[test]
#[cfg(feature = "beta-pair")]
#[ignore = "reads a real local ISO, copies it only inside a temporary test directory"]
fn full_kit_temp_staging_preserves_previous_installation() -> Result<()> {
    let bundle = isolated_pair()?;
    let src = PathBuf::from(std::env::var_os("FURROS_DL_TEST_ISO").context("test image")?);
    let len = src.metadata()?.len();
    let dir = tempfile::tempdir()?;
    let old_image = dir.path().join("FurrOS");
    let old_esp = dir.path().join("EFI").join("FurrOS-Live");
    fs::create_dir(&old_image)?;
    fs::create_dir_all(&old_esp)?;
    fs::write(old_image.join(ISO_NAME), b"previous ISO")?;
    fs::write(old_esp.join(EFI_NAME), b"previous loader")?;
    let dest = Destination {
        images: dir.path().join("FurrOS-Beta5"),
        loaders: dir.path().join("EFI").join(EFI_DIR),
        boot: target(),
    };
    let probes = Cell::new(0);
    assert!(stage::available(&dest.images, &bundle)?);
    let result = stage::prepare(&src, len, &dest, &bundle, || {
        probes.set(probes.get() + 1);
        Ok(())
    }, &mut quiet)?;
    assert_eq!(result, stage::Staged::Ready);
    assert_eq!(probes.get(), 2);
    drop(verify_pair(&dest, &bundle, Some(len))?);
    assert_eq!(hash(&fs::read(dest.loaders.join(EFI_NAME))?), "eb47ac12aef6c6561e3a196c15832c33c89345218a8e60dad66e239c04a743fd");
    assert_eq!(fs::read(old_image.join(ISO_NAME))?, b"previous ISO");
    assert_eq!(fs::read(old_esp.join(EFI_NAME))?, b"previous loader");
    println!("Verified isolated Live files for {} ({len} bytes)", bundle.hash(len)?);
    dir.close()?;
    Ok(())
}

/// Run against both same-length and changed-length rebuilds. Only the new
/// digest may pass the final verification used by the restart action.
#[test]
#[cfg(feature = "beta-pair")]
#[ignore = "requires the original and updated local Beta 5 images"]
fn full_kit_replaces_only_the_verified_previous_image() -> Result<()> {
    let bundle = isolated_pair()?;
    let previous = PathBuf::from(std::env::var_os("FURROS_DL_PREVIOUS_ISO").context("old ISO")?);
    let next = PathBuf::from(std::env::var_os("FURROS_DL_TEST_ISO").context("updated ISO")?);
    let len = next.metadata()?.len();
    let old_len = previous.metadata()?.len();
    let dir = tempfile::tempdir()?;
    let dest = temp_dest(dir.path());
    fs::create_dir_all(&dest.images)?;
    fs::create_dir_all(&dest.loaders)?;
    let image = dest.images.join(ISO_NAME);
    fs::copy(&previous, &image)?;
    let loader = bundle.loader(dest.boot.windows)?;
    fs::write(dest.loaders.join(EFI_NAME), &loader)?;
    assert!(stage::available(&dest.images, &bundle)?);
    assert!(verify_pair(&dest, &bundle, Some(old_len)).is_err());
    assert!(stage::prepare(&previous, old_len, &dest, &bundle, || Ok(()), &mut quiet).is_err());
    // A previous size is insufficient. Neither a modified ISO nor a
    // mismatching loader may be taken over or removed.
    let first = fs::read(&dest.loaders.join(EFI_NAME))?;
    let mut broken = first.clone();
    broken[0] ^= 1;
    fs::write(dest.loaders.join(EFI_NAME), &broken)?;
    assert!(verify_pair(&dest, &bundle, None).is_err());
    fs::write(dest.loaders.join(EFI_NAME), first)?;
    let flip = || -> Result<()> {
        use std::io::{Read, Seek, Write};
        let mut f = fs::OpenOptions::new().read(true).write(true).open(&image)?;
        let mut byte = [0];
        f.read_exact(&mut byte)?;
        f.rewind()?;
        f.write_all(&[byte[0] ^ 1])?;
        Ok(())
    };
    flip()?;
    assert!(verify_pair(&dest, &bundle, None).is_err());
    flip()?;
    let probes = Cell::new(0);
    let result = stage::prepare(&next, len, &dest, &bundle, || {
        probes.set(probes.get() + 1);
        Ok(())
    }, &mut quiet)?;
    assert_eq!(result, stage::Staged::Ready);
    assert_eq!(probes.get(), 2);
    drop(verify_pair(&dest, &bundle, Some(len))?);
    assert_eq!(fs::read(dest.loaders.join(EFI_NAME))?, loader);
    dir.close()?;
    Ok(())
}
