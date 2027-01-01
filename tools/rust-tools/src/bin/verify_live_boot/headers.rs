use anyhow::{ensure, Context, Result};
use std::collections::{BTreeMap, BTreeSet};

pub struct Layout {
    pub uuid: String,
    pub efi_offset: u64,
    pub efi_size: u64,
}

pub fn layout(text: &str, bytes: u64) -> Result<Layout> {
    let mut bios = false;
    let mut esp = None;
    let mut date = None;
    let mut efi = BTreeSet::new();
    let mut partitions = BTreeMap::new();
    let mut label = None;
    for (field, data) in text.lines().filter_map(|s| s.split_once(':')) {
        let data = data.trim();
        let fields: Vec<_> = data.split_ascii_whitespace().collect();
        match field.trim() {
            "Volume Id" => label = Some(data),
            "Modif. Time" => date = Some(data),
            "El Torito boot img" => match fields.as_slice() {
                [_, "BIOS", "y", "none", ..] => bios = true,
                [_, "UEFI", "y", "none", .., lba] => {
                    ensure!(esp.is_none(), "Multiple UEFI boot images");
                    esp = Some(
                        lba.parse::<u64>()?
                            .checked_mul(2048)
                            .context("Invalid EFI address")?,
                    );
                }
                _ => {}
            },
            "GPT type GUID"
                if fields.len() == 2
                    && fields[1].eq_ignore_ascii_case("28732ac11ff8d211ba4b00a0c93ec93b") =>
            {
                efi.insert(fields[0]);
            }
            "GPT start and size" if fields.len() == 3 => {
                let start = fields[1]
                    .parse::<u64>()?
                    .checked_mul(512)
                    .context("GPT address too large")?;
                let size = fields[2]
                    .parse::<u64>()?
                    .checked_mul(512)
                    .context("GPT size too large")?;
                ensure!(
                    partitions.insert(fields[0], (start, size)).is_none(),
                    "Duplicate GPT partition"
                );
            }
            _ => {}
        }
    }
    ensure!(
        label == Some("FURROS_10"),
        "Missing FurrOS ISO volume label"
    );
    ensure!(bios, "Missing BIOS El Torito entry");
    let efi_offset = esp.context("Missing UEFI El Torito entry")?;
    ensure!(
        efi_offset > 0 && efi.len() == 1,
        "Expected a single EFI system partition"
    );
    let (start, size) = partitions
        .get(efi.first().unwrap())
        .context("EFI partition not found")?;
    ensure!(
        *start == efi_offset
            && *size > 0
            && start.checked_add(*size).is_some_and(|end| end <= bytes),
        "UEFI boot entry and USB partition disagree or extend beyond the ISO"
    );
    let d = date.context("Missing ISO modification time")?;
    ensure!(
        d.len() == 16 && d.bytes().all(|c| c.is_ascii_digit()),
        "Invalid ISO timestamp"
    );
    let uuid = format!(
        "{}-{}-{}-{}-{}-{}-{}",
        &d[..4],
        &d[4..6],
        &d[6..8],
        &d[8..10],
        &d[10..12],
        &d[12..14],
        &d[14..]
    );
    Ok(Layout {
        uuid,
        efi_offset,
        efi_size: *size,
    })
}

// Linux/x86 boot protocol, fields header and kernel_version.
pub fn kernel(header: &[u8]) -> Result<&str> {
    ensure!(
        header.len() >= 0x210 && &header[0x202..0x206] == b"HdrS",
        "Missing Linux boot header"
    );
    let offset = u16::from_le_bytes(header[0x20e..0x210].try_into()?) as usize;
    ensure!(offset > 0, "Kernel has no release string");
    let text = header
        .get(0x200 + offset..)
        .context("Invalid kernel version offset")?;
    let end = text
        .iter()
        .position(|v| *v == 0)
        .context("Unterminated kernel version")?;
    let value = std::str::from_utf8(&text[..end])?
        .split_ascii_whitespace()
        .next()
        .context("No kernel version")?;
    ensure!(
        value.len() <= 128
            && value.starts_with(|c: char| c.is_ascii_digit())
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b)),
        "Invalid kernel release"
    );
    Ok(value)
}

pub fn microcode(early: &str) -> Result<()> {
    for vendor in ["AuthenticAMD", "GenuineIntel"] {
        let path = format!("kernel/x86/microcode/{vendor}.bin");
        let count = early
            .lines()
            .map(|s| s.trim_start_matches("./").trim_start_matches('/'))
            .filter(|&s| s == path)
            .count();
        ensure!(
            count == 1,
            "Expected one early microcode entry for {vendor}"
        );
    }
    Ok(())
}

pub fn initramfs(files: &str, release: &str) -> Result<()> {
    let names = files
        .lines()
        .map(|p| p.trim_start_matches("./").trim_start_matches('/'))
        .collect::<BTreeSet<_>>();
    ensure!(
        names.contains("hooks/archiso") && names.contains("hooks/archiso_loop_mnt"),
        "Missing Archiso hooks for {release}"
    );
    let modules = names
        .iter()
        .filter_map(|n| n.strip_prefix("usr/lib/modules/"))
        .filter_map(|n| n.split_once('/'))
        .filter(|(_, path)| path.contains(".ko"))
        .map(|(r, _)| r)
        .collect::<BTreeSet<_>>();
    ensure!(
        modules.len() == 1 && modules.contains(release),
        "Modules {modules:?} do not match {release}"
    );
    for component in ["/fs/overlayfs/overlay.ko", "/fs/squashfs/squashfs.ko"] {
        ensure!(
            names.iter().any(|name| name.contains(component)),
            "Missing {component} for {release}"
        );
    }
    Ok(())
}

pub fn efi(image: &[u8], machine: u16) -> Result<()> {
    ensure!(
        image.len() >= 64 && image.starts_with(b"MZ"),
        "Invalid EFI header"
    );
    let offset = u32::from_le_bytes(image[60..64].try_into()?) as usize;
    let pe = image.get(offset..).context("Invalid PE offset")?;
    ensure!(
        pe.len() >= 6 && pe.starts_with(b"PE\0\0") && u16::from_le_bytes([pe[4], pe[5]]) == machine,
        "Wrong EFI machine type"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE:&str="El Torito boot img : 1 BIOS y none 0 0 4 25\nEl Torito boot img : 2 UEFI y none 0 0 0 16\nGPT type GUID : 3 28732ac11ff8d211ba4b00a0c93ec93b\nGPT start and size : 3 64 128\nVolume Id : FURROS_10\nModif. Time : 2026123004370000";
    #[test]
    fn usb_and_optical_layout_match() {
        let r = layout(SAMPLE, 98304).unwrap();
        assert_eq!(r.uuid, "2026-12-30-04-37-00-00");
        assert_eq!(r.efi_offset, 32768);
        assert!(layout(SAMPLE, 98303).is_err());
        for bad in [
            SAMPLE.replace("64 128", "65 128"),
            SAMPLE.replace("BIOS", ""),
            SAMPLE.replace("y none", "n none"),
            SAMPLE.replace("FURROS_10", "ARCH"),
            SAMPLE.replace("64 128", "64 18446744073709551615"),
        ] {
            assert!(layout(&bad, 2_000_000).is_err());
        }
    }
    #[test]
    fn both_microcode_archives_are_required_once() {
        let amd = "./kernel/x86/microcode/AuthenticAMD.bin\n";
        let intel = "kernel/x86/microcode/GenuineIntel.bin\n";
        microcode(&format!("{intel}{amd}")).unwrap();
        for invalid in [
            amd.to_string(),
            intel.to_string(),
            format!("{amd}{intel}{amd}"),
        ] {
            assert!(microcode(&invalid).is_err());
        }
    }

    #[test]
    fn module_tree_matches_exactly() {
        let files="hooks/archiso\nhooks/archiso_loop_mnt\nusr/lib/modules/7.3/kernel/fs/overlayfs/overlay.ko.zst\nusr/lib/modules/7.3/kernel/fs/squashfs/squashfs.ko.zst";
        initramfs(files, "7.3").unwrap();
        assert!(initramfs(files, "7.3-lts").is_err());
        assert!(initramfs(&files.replace("overlay.ko", "dummy.ko"), "7.3").is_err());
        assert!(initramfs(&files.replace("hooks/archiso\n", ""), "7.3").is_err());
    }
    #[test]
    fn reject_malformed_headers() {
        let mut b = [0u8; 1024];
        assert!(kernel(&b).is_err());
        b[0x202..0x206].copy_from_slice(b"HdrS");
        b[0x20e] = 0x20;
        b[0x220..0x227].copy_from_slice(b"7.3-lts");
        assert_eq!(kernel(&b).unwrap(), "7.3-lts");
        b[0x20f] = 0xff;
        assert!(kernel(&b).is_err());
        b[..2].copy_from_slice(b"MZ");
        b[60] = 64;
        b[64..70].copy_from_slice(b"PE\0\0\x4c\x01");
        efi(&b, 0x14c).unwrap();
        assert!(efi(&b, 0x8664).is_err());
        assert!(efi(&b[..65], 0x14c).is_err());
    }
}
