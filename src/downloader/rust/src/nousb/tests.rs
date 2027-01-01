use super::*;
use serde_json::json;
const ISO: u64 = 4_909_891_584;
fn data() -> Value {
    serde_json::from_str(include_str!("example.json")).unwrap()
}
fn test(v: &Value, key: &str, state: State) {
    let r = assess(v, Some(ISO));
    assert_eq!(r.check(key).unwrap().state, state, "{key}");
    if state != Pass {
        assert!(!r.compatible());
    }
}

#[test]
fn capacities_and_distinct_live_conditions() {
    let mut m = data();
    m["disks"][0]["largest_free"] = json!(MIN_UNALLOCATED);
    let r = assess(&m, Some(ISO));
    assert!(r.compatible());
    assert_eq!(r.checks.len(), 12);
    m["disks"][0]["largest_free"] = json!(MIN_UNALLOCATED - 1);
    test(&m, "unallocated", Fail);
    assert_eq!(assess(&m, Some(ISO)).boot_state(), Pass);
    m["esp_volume"]["free"] = json!(MIN_ESP_FREE - 1);
    test(&m, "esp_free", Fail);
    m["windows_volume"]["free"] = json!(ISO + GIB - 1);
    test(&m, "windows_free", Fail);
    for size in [None, Some(0), Some(u64::MAX)] {
        assert_eq!(assess(&data(), size).boot_state(), Unknown);
    }
}

#[test]
fn missing_and_ambiguous_measurements_do_not_pass() {
    for (field, val, key, state) in [
        ("/firmware", json!("legacy"), "firmware", Fail),
        ("/firmware", json!("unknown"), "firmware", Unknown),
        ("/secure_boot", json!(true), "secure_boot", Fail),
        ("/secure_boot", json!(0), "secure_boot", Unknown),
        ("/esp_volume/number", json!(3), "esp_free", Unknown),
        ("/esp_volume/fs", json!("NTFS"), "esp", Fail),
        ("/esp_volume/free", json!(true), "esp_free", Unknown),
        ("/disks/0/bus", json!("RAID"), "disk", Unknown),
        ("/disks/0/style", json!("mbr"), "gpt", Fail),
        ("/disks/0/is_readonly", json!(true), "gpt", Fail),
        ("/physical_disks", json!([0, 0]), "disk", Unknown),
        ("/partitions/2/number", json!(2), "esp", Unknown),
        ("/partitions/2/type", json!(EFI_GUID), "esp", Fail),
        ("/partitions/2/type", json!("not a GUID"), "esp", Unknown),
        ("/windows_volume/fs", json!("fat32"), "windows_ntfs", Fail),
        ("/windows_volume/dirty", json!(true), "dirty_bit", Fail),
        (
            "/windows_volume/free",
            json!(75 * GIB),
            "windows_free",
            Unknown,
        ),
        ("/encryption/method", json!("Aes"), "encryption", Unknown),
        ("/encryption/percent", json!(1), "encryption", Fail),
        (
            "/encryption/conversion",
            json!("DecryptionPaused"),
            "encryption",
            Fail,
        ),
        ("/encryption/protection", json!("On"), "encryption", Fail),
    ] {
        let mut m = data();
        *m.pointer_mut(field).unwrap() = val;
        test(&m, key, state);
    }
}

#[test]
fn ram_reserved_for_graphics_can_prevent_copying_an_offline_image() {
    let mut m = data();
    let offline = 5_772_476_416_u64;
    m["windows_volume"]["free"] = json!(offline + STAGING_MARGIN);
    let needed = (offline * 4).div_ceil(3);
    m["visible_memory"] = json!(6 * GIB);
    let r = assess(&m, Some(offline));
    assert_eq!(r.boot_state(), Fail);
    let c = r.check("memory").unwrap();
    assert_eq!((c.reason, c.required), ("memory_live", Some(needed)));
    assert_eq!(assess(&m, Some(2_952_790_016)).boot_state(), Pass);
    m["visible_memory"] = json!(needed - 1);
    assert_eq!(assess(&m, Some(offline)).boot_state(), Fail);
    for lang in ["ru", "en", "de", "es", "pl"] {
        let view = view::render(&r, lang);
        assert!(view["body"].as_str().unwrap().contains("USB"));
    }
    m["visible_memory"] = json!(needed);
    assert_eq!(assess(&m, Some(offline)).boot_state(), Pass);
}

#[test]
fn memory_and_denied_queries() {
    let mut m = data();
    m["installed_memory"] = json!(MIN_RAM - 1);
    m["visible_memory"] = json!(MIN_RAM);
    test(&m, "memory", Fail);
    m["installed_memory"] = Value::Null;
    m["visible_memory"] = json!(MIN_RAM - RAM_RESERVE);
    test(&m, "memory", Pass);
    m["visible_memory"] = json!(MIN_RAM - RAM_RESERVE - 1);
    test(&m, "memory", Unknown);
    m["memory_modules"] = json!([4 * GIB, 4 * GIB]);
    test(&m, "memory", Pass);
    m["memory_modules"] = json!([1, u64::MAX]);
    test(&m, "memory", Unknown);
    m["denied"] = json!(["disk", "esp_free", "disk", null, 42, "other"]);
    let r = assess(&m, None);
    assert_eq!(r.denied, ["disk", "esp_free"]);
    assert_eq!(r.boot_state(), Unknown);
}

#[test]
fn layout_requires_complete_nonoverlapping_bounds() {
    let mut m = data();
    m["disks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"number":1,"bus":"ata"}));
    m["physical_disks"] = json!([1, 0]);
    test(&m, "disk", Fail);
    let r = assess(&m, Some(ISO));
    assert_eq!(r.windows_disk, Some(0));
    assert_eq!(r.windows_partitions.len(), 3);
    assert_eq!(r.windows_partitions[1].role, "windows");
    assert_eq!(r.windows_partitions[1].drive, "C:");
    for (field, v) in [
        ("/disks/0/largest_free", 30 * GIB),
        ("/partitions/1/offset", MIB),
        ("/partitions/1/offset", u64::MAX),
        ("/partitions/0/size", 0),
    ] {
        let mut m = data();
        *m.pointer_mut(field).unwrap() = json!(v);
        let r = assess(&m, Some(ISO));
        assert!(r.windows_partitions.is_empty());
        assert_eq!(r.check("unallocated").unwrap().state, Unknown);
    }
}

#[test]
fn localized_reports_show_known_and_unknown_values() {
    for lang in ["ru", "en", "de", "es", "pl"] {
        for m in [
            data(),
            json!({}),
            json!({"firmware":"legacy","elevated":false}),
        ] {
            let view = view::render(&assess(&m, Some(ISO)), lang);
            assert!(!view["summary"].as_str().unwrap().is_empty());
            let text = view["body"].as_str().unwrap();
            assert!(text.contains("<h3>"));
            assert!(!text.contains("{}"));
            assert_eq!(text.contains("#2 C:"), m["disks"].is_array());
        }
    }
}

#[test]
fn first_screen_identifies_the_actual_problem() {
    let mut machine = data();
    machine["installed_memory"] = Value::Null;
    let report = assess(&machine, Some(90 * GIB));
    assert_eq!(report.boot_state(), Fail);
    let shown = view::dialog(report, "en");
    let html = shown["body"].as_str().unwrap();
    let data: Value = serde_json::from_str(include_str!("report.json")).unwrap();
    let pos = |key: &str| {
        html.find(data["labels"]["en"][key].as_str().unwrap())
            .unwrap()
    };
    assert!(pos("windows_free") < pos("memory"));
    assert!(pos("memory") < pos("firmware"));
    assert!(
        pos("firmware")
            < html
                .find(view::strings("en")["alongside"].as_str().unwrap())
                .unwrap()
    );
}
