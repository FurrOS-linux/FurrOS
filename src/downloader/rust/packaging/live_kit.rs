//! Relocate the two paths in the reviewed GRUB template, keeping all PE
//! offsets and the length of the embedded configuration unchanged. Both
//! input and output are pinned. Nothing is read from the Windows ESP.
use sha2::{Digest, Sha256};

fn only(data: &[u8], needle: &[u8]) -> usize {
    let mut hits = data.windows(needle.len()).enumerate().filter(|(_, s)| *s == needle);
    let at = hits.next().expect("Missing Live path").0;
    assert!(hits.next().is_none(), "Repeated Live path");
    at
}

pub fn isolate(mut bytes: Vec<u8>) -> Vec<u8> {
    // tools/rust-tools/src/bin/build_live_efi.rs pads this block with spaces.
    const CAPACITY: usize = 475;
    let start = only(&bytes, b"set fid=11111111-2222-3333-4444-555555555555");
    let config = &mut bytes[start..start + CAPACITY];
    let cfg = std::str::from_utf8(config).expect("Invalid embedded GRUB config");
    assert_eq!(cfg.matches("FurrOS/live.iso").count(), 3);
    let relocated = cfg.trim_end_matches(' ').replace("FurrOS/live.iso", "FurrOS-Beta5/live.iso");
    assert!(relocated.ends_with("exit\n") && relocated.len() <= CAPACITY);
    config.fill(b' ');
    config[..relocated.len()].copy_from_slice(relocated.as_bytes());
    let prefix = only(&bytes, b"/EFI/FurrOS-Live");
    bytes[prefix..prefix + b"/EFI/FurrOS-Live".len()].copy_from_slice(b"/EFI/FurrOS-Beta");
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        include_str!("../src/live/kit.sha256").trim(),
        "Unexpected isolated Live template"
    );
    bytes
}
