//! The choice in the installer changes the default boot entry, not the package set.
//! Arch packages go through pacstrap. CachyOS is signed and shipped with FurrOS.
pub const ARCH: [&str; 3] = ["linux", "linux-zen", "linux-lts"];
pub const ARCH_HEADERS: [&str; 3] = ["linux-headers", "linux-zen-headers", "linux-lts-headers"];
pub const CACHY: &str = "linux-cachyos";
pub const CACHY_HEADERS: &str = "linux-cachyos-headers";
pub const ALL: [&str; 4] = [ARCH[0], ARCH[1], ARCH[2], CACHY];

#[test]
fn headers_match_each_kernel() {
    for (name, headers) in ALL
        .into_iter()
        .zip(ARCH_HEADERS.into_iter().chain([CACHY_HEADERS]))
    {
        assert_eq!(format!("{name}-headers"), headers);
    }
}
