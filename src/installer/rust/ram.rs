//! Both frontends must agree before the installer changes disk layout.
//! Allow for memory reserved by firmware on a 2 GiB machine. MemAvailable
//! varies during the session and includes reclaimable cache.
pub const MIN_MIB: u64 = 1536;

pub fn total_mib(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|s| s.strip_prefix("MemTotal:"))?;
    let mut fields = line.split_whitespace();
    let kib = fields.next()?.parse::<u64>().ok()?;
    (fields.next() == Some("kB") && fields.next().is_none() && kib > 0).then_some(kib / 1024)
}

#[test]
fn memory_gate_uses_total_and_rounds_down() {
    for s in [
        "",
        "MemTotal: 0 kB",
        "MemTotal: -2 kB",
        "MemTotal: 8192 MB",
        "MemAvailable: 9999999 kB",
    ] {
        assert_eq!(total_mib(s), None);
    }
    for (kib, allowed) in [
        (715144, false),
        (972672, false),
        (1572863, false),
        (1572864, true),
        (1991168, true),
    ] {
        let s = format!("MemFree: 30000 kB\nMemTotal:   {kib} kB\nMemAvailable: 9100 kB\n");
        assert_eq!(total_mib(&s).unwrap() >= MIN_MIB, allowed);
    }
}
