//! Keep the wizard and the privileged preflight on the same catalog estimates.
use serde_json::Value;

// Arch installs four kernels. Keep space to build a replacement initramfs
// alongside the existing images, including early NVIDIA modules.
pub fn boot_bytes(ubuntu: bool) -> u64 {
    if ubuntu {
        1 << 30
    } else {
        2 << 30
    }
}

pub fn whole_root_bytes(disk: u64, ubuntu: bool, uefi: bool) -> Option<u64> {
    // GPT alignment at each end, plus the 1 MiB BIOS partition on legacy systems.
    let overhead = if uefi { 2 } else { 3 };
    // sfdisk ends the last partition on a full MiB before the backup GPT.
    let aligned_disk = disk & !((1 << 20) - 1);
    aligned_disk.checked_sub(boot_bytes(ubuntu) + (overhead << 20))
}

pub fn estimate_mib(
    catalog: &Value,
    ubuntu: bool,
    desktop: &str,
    apps: &[&str],
    btrfs: bool,
    swap_mib: u64,
) -> u64 {
    let est = &catalog["storage_estimates_mib"];
    let base = if ubuntu { "ubuntu" } else { "arch" };
    let dev = apps
        .iter()
        .any(|id| matches!(*id, "dev" | "bypass-zapret2" | "bypass-tgwsproxy"));
    let programs = catalog["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|app| btrfs || app["needs_btrfs"] != true)
        .filter_map(|app| app["id"].as_str())
        .filter(|id| apps.contains(id) && !(*id == "aur" && dev))
        .map(|id| est["apps"][id].as_u64().unwrap_or(0))
        .sum::<u64>();
    (est["base"][base].as_u64().unwrap_or(0)
        + est["desktops"][desktop].as_u64().unwrap_or(0)
        + programs)
        .saturating_add(swap_mib)
}

pub fn fits(root_bytes: u64, estimate_mib: u64, cache_bytes: u64) -> bool {
    estimate_mib
        .checked_mul(1 << 20)
        .and_then(|n| n.checked_add(cache_bytes))
        .is_some_and(|required| required <= root_bytes)
}

#[test]
fn dedicated_boot_space_by_edition() {
    assert_eq!(boot_bytes(false), 2_147_483_648);
    assert_eq!(boot_bytes(true), 1_073_741_824);
    assert_eq!(
        whole_root_bytes(40 << 30, false, true),
        Some(40_800_092_160)
    );
    assert_eq!(
        whole_root_bytes(40 << 30, false, false),
        Some(40_799_043_584)
    );
    assert_eq!(whole_root_bytes(2 << 30, false, false), None);
}

#[test]
fn does_not_count_a_partial_mib_reserved_by_gpt() {
    for ubuntu in [false, true] {
        for uefi in [false, true] {
            let disk = 20u64 << 30;
            let root = whole_root_bytes(disk, ubuntu, uefi).unwrap();
            for tail in [512, 4096, 16384, 20480] {
                assert_eq!(whole_root_bytes(disk + tail, ubuntu, uefi), Some(root));
            }
            assert_eq!(
                whole_root_bytes(disk + (1 << 20), ubuntu, uefi),
                Some(root + (1 << 20))
            );
        }
    }
}

#[test]
fn includes_peak_cache_and_rejects_overflow() {
    assert!(fits(10 << 30, 8192, 2 << 30));
    assert!(!fits(10 << 30, 8192, (2 << 30) + 1));
    assert!(!fits(u64::MAX, u64::MAX, 1));
}
