//! Keep the wizard and the privileged preflight on the same catalog estimates.
use serde_json::Value;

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
fn includes_peak_cache_and_rejects_overflow() {
    assert!(fits(10 << 30, 8192, 2 << 30));
    assert!(!fits(10 << 30, 8192, (2 << 30) + 1));
    assert!(!fits(u64::MAX, u64::MAX, 1));
}
