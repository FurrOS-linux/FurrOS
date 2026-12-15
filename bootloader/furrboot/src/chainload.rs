//! Discover distinct EFI boot managers. Each manager chooses the installed OS or kernel it starts.

extern crate alloc;

use alloc::{format, string::String, vec::Vec};

pub const WINDOWS_PATH: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";
pub const WINDOWS_ALIAS: &str = "auto-windows";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Windows,
    Linux,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub kind: Kind,
    pub path: String,
    pub title: String,
}

pub struct Volume {
    pub path: Vec<u8>,
    pub partition: Option<String>,
    pub partition_number: Option<u32>,
    pub volume_label: Option<String>,
    pub device: String,
    pub programs: Vec<Program>,
}

pub struct Target<H> {
    pub volume: H,
    pub id: String,
    pub partition: String,
    pub partition_number: Option<u32>,
    pub volume_label: Option<String>,
    pub device: String,
    pub local: bool,
    pub program: Program,
}

impl<H> Target<H> {
    pub fn location(&self, partition_label: &str) -> String {
        let mut detail = Vec::new();
        if let Some(number) = self.partition_number {
            detail.push(format!("{partition_label} {number}"));
        }
        if let Some(label) = &self.volume_label {
            let label: String = label
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(24)
                .collect();
            if !label.is_empty() {
                detail.push(label);
            }
        }
        detail.push(if self.device.is_empty() {
            self.partition.clone()
        } else {
            self.device.clone()
        });
        detail.join(" · ")
    }
}

/// Check the PE/COFF headers without reading the whole image. Firmware validates
/// the image and applies its Secure Boot policy on LoadImage.
pub fn is_efi_application(mut read: impl FnMut(u64, &mut [u8]) -> bool) -> bool {
    let mut dos = [0; 64];
    if !read(0, &mut dos) || &dos[..2] != b"MZ" {
        return false;
    }
    let pe_offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    if pe_offset < 64 {
        return false;
    }
    let mut pe = [0; 94];
    if !read(pe_offset.into(), &mut pe) {
        return false;
    }
    let word = |offset: usize| u16::from_le_bytes(pe[offset..offset + 2].try_into().unwrap());
    let sections = u64::from(word(6));
    let optional = u64::from(word(20));
    if &pe[..4] != b"PE\0\0"
        || word(4) != 0x8664 // AMD64
        || sections == 0
        || optional < 112 // Base PE32+ optional header
        || word(24) != 0x20b // PE32+
        || word(92) != 10
    // EFI_APPLICATION
    {
        return false;
    }
    let table_end = u64::from(pe_offset) + 24 + optional + sections * 40;
    read(table_end - 1, &mut [0])
}

/// Exclude the generic removable path and FurrOS itself. Within each Linux
/// vendor directory, shim and GRUB are two stages of the same boot manager.
pub fn programs(directories: &[String], mut bootable: impl FnMut(&str) -> bool) -> Vec<Program> {
    let mut found = Vec::new();
    if bootable(WINDOWS_PATH) {
        found.push(Program {
            kind: Kind::Windows,
            path: WINDOWS_PATH.into(),
            title: "Windows".into(),
        });
    }
    for vendor in directories {
        if vendor.starts_with('.')
            || vendor.is_empty()
            || !vendor
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_. ".contains(&c))
            || ["BOOT", "FurrOS", "Microsoft", "Linux"]
                .iter()
                .any(|excluded| vendor.eq_ignore_ascii_case(excluded))
        {
            continue;
        }
        let stem = format!(r"\EFI\{vendor}\");
        let (path, title) = if vendor.eq_ignore_ascii_case("systemd") {
            (format!("{stem}systemd-bootx64.efi"), "systemd-boot".into())
        } else {
            let Some(grub) = ["grubx64.efi", "grub.efi"]
                .iter()
                .map(|name| format!("{stem}{name}"))
                .find(|p| bootable(p))
            else {
                continue;
            };
            let shim = format!("{stem}shimx64.efi");
            // shim normally starts grubx64.efi in the same directory.
            let loader = if grub.ends_with("grubx64.efi") && bootable(&shim) {
                shim
            } else {
                grub
            };
            (loader, vendor.clone())
        };
        if !vendor.eq_ignore_ascii_case("systemd") || bootable(&path) {
            found.push(Program {
                kind: Kind::Linux,
                path,
                title,
            });
        }
    }
    found
}

fn hash(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xcbf29ce484222325u64, |v, b| {
        (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

pub fn discover<H: Copy + Eq>(
    own: Option<H>,
    handles: &[H],
    mut probe: impl FnMut(H) -> Option<Volume>,
) -> Vec<Target<H>> {
    let mut found: Vec<(Vec<u8>, Target<H>)> = Vec::new();
    for h in own
        .into_iter()
        .chain(handles.iter().copied().filter(|h| Some(*h) != own))
    {
        let Some(volume) = probe(h) else { continue };
        let key = hash(volume.path.iter().copied());
        for program in volume.programs {
            // Keep the existing Windows IDs. Including the whole hardware device
            // path distinguishes cloned partitions with the same GPT GUID.
            let id = match program.kind {
                Kind::Windows => format!("{WINDOWS_ALIAS}-{key:016x}"),
                Kind::Linux => {
                    // Shim and GRUB are two stages of the same manager. Keep
                    // the ID if an update changes which stage is available.
                    let directory = program.path.rsplit_once('\\').unwrap().0;
                    let directory_key = hash(directory.bytes().map(|b| b.to_ascii_lowercase()));
                    format!("auto-linux-{key:016x}-{directory_key:016x}")
                }
            };
            if found
                .iter()
                .any(|(path, target)| path == &volume.path && target.id == id)
            {
                continue;
            }
            let target = Target {
                volume: h,
                id,
                device: volume.device.clone(),
                partition_number: volume.partition_number,
                volume_label: volume.volume_label.clone(),
                partition: volume
                    .partition
                    .clone()
                    .unwrap_or_else(|| format!("UEFI {key:016x}")),
                local: Some(h) == own,
                program,
            };
            found.push((volume.path.clone(), target));
        }
    }
    found.sort_by(|(_, a), (_, b)| b.local.cmp(&a.local).then(a.id.cmp(&b.id)));
    found.into_iter().map(|(_, target)| target).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    Choose,
    Boot(usize),
}

pub fn select_windows<H>(targets: &[Target<H>], id: &str) -> Option<Selection> {
    if id == WINDOWS_ALIAS {
        return match targets.len() {
            0 => None,
            1 => Some(Selection::Boot(0)),
            _ => Some(Selection::Choose),
        };
    }
    targets.iter().position(|t| t.id == id).map(Selection::Boot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, fs, path::PathBuf};

    fn pe() -> Vec<u8> {
        let mut data = vec![0; 368];
        data[..2].copy_from_slice(b"MZ");
        data[60..64].copy_from_slice(&64u32.to_le_bytes());
        data[64..68].copy_from_slice(b"PE\0\0");
        data[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        data[70..72].copy_from_slice(&1u16.to_le_bytes());
        data[84..86].copy_from_slice(&0xf0u16.to_le_bytes());
        data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        data[156..158].copy_from_slice(&10u16.to_le_bytes());
        data
    }

    fn image(data: &[u8]) -> bool {
        is_efi_application(|pos, buffer| {
            let start = pos as usize;
            let Some(bytes) = data.get(start..start + buffer.len()) else {
                return false;
            };
            buffer.copy_from_slice(bytes);
            true
        })
    }

    fn volume(path: &[u8], directories: &[&str], files: &[(&str, Vec<u8>)]) -> Volume {
        let dirs: Vec<String> = directories.iter().map(|name| (*name).into()).collect();
        let tree: BTreeMap<_, _> = files
            .iter()
            .map(|(name, data)| (name.to_ascii_lowercase(), data))
            .collect();
        Volume {
            path: path.into(),
            partition: Some("abaaba01-d3f7-4a2d-997c-a0952258bba1".into()),
            partition_number: path.last().copied().map(u32::from),
            volume_label: None,
            device: format!("{path:?}"),
            programs: programs(&dirs, |filename| {
                tree.get(&filename.to_ascii_lowercase())
                    .is_some_and(|bytes| image(bytes))
            }),
        }
    }

    #[test]
    fn chooser_displays_partition_number_and_optional_volume_label() {
        let probe = |h| {
            let mut item = volume(&[1, h], &["Microsoft"], &[(WINDOWS_PATH, pe())]);
            item.device = "Pci(0x2,0x0)".into();
            if h == 3 {
                item.volume_label = Some("  Windows\t  ".into());
            }
            Some(item)
        };
        let targets = discover(Some(1), &[1, 3], probe);
        assert_eq!(targets[0].location("Раздел"), "Раздел 1 · Pci(0x2,0x0)");
        assert_eq!(
            targets[1].location("Partition"),
            "Partition 3 · Windows · Pci(0x2,0x0)"
        );
        assert_eq!(
            targets[1].id,
            format!("{WINDOWS_ALIAS}-{:016x}", hash([1, 3].into_iter()))
        );
    }

    #[test]
    fn only_x64_efi_applications_pass_header_checks() {
        let good = pe();
        assert!(image(&good));
        assert!(!image(&good[..64]));
        assert!(!image(&good[..157]));
        assert!(!image(&good[..367]));
        assert!(!image(&[]));
        for position in [0, 60, 64, 69, 84, 89, 156] {
            let mut bad = good.clone();
            bad[position] = if position == 84 { 0 } else { 0xff };
            assert!(!image(&bad), "header offset {position}");
        }
    }

    #[test]
    fn one_windows_manager_with_shared_bcd_is_one_choice() {
        let hidden = [(
            r"\EFI\Microsoft\Boot\BCD",
            b"fixture with two entries".to_vec(),
        )];
        let files = [(WINDOWS_PATH, pe()), hidden[0].clone()];
        let windows = discover(Some(1), &[1, 2, 3], |h| match h {
            1 => Some(volume(&[1, 1], &["Microsoft"], &files)),
            2 => Some(volume(&[1, 2], &["Microsoft"], &hidden)),
            3 => Some(volume(
                &[2, 1],
                &["Microsoft"],
                &[(WINDOWS_PATH, vec![1, 2])],
            )),
            _ => None,
        });
        assert_eq!(windows.len(), 1);
        assert!(windows[0].local);
        assert_eq!(windows[0].program.path, WINDOWS_PATH);
        assert_eq!(
            select_windows(&windows, WINDOWS_ALIAS),
            Some(Selection::Boot(0))
        );
        assert_eq!(select_windows(&windows, "auto-windows-missing"), None);
    }

    #[test]
    fn multiple_esp_on_the_same_disk_and_on_another_disk_get_distinct_targets() {
        let probe = |h| {
            let dp: &[u8] = match h {
                1 => &[0, 1],     // first disk, FurrBoot ESP
                2 | 4 => &[0, 2], // second ESP on the first disk, two firmware handles
                3 => &[1, 1],     // cloned GPT partition on a different disk
                _ => return None,
            };
            Some(volume(dp, &["Microsoft"], &[(WINDOWS_PATH, pe())]))
        };
        let first = discover(Some(1), &[1, 2, 3, 4], probe);
        let reordered = discover(Some(1), &[3, 4, 2, 1], probe);
        assert_eq!(first.len(), 3);
        assert_eq!(first[0].volume, 1);
        assert_eq!(
            first[0].id,
            format!("{WINDOWS_ALIAS}-{:016x}", hash([0, 1].into_iter()))
        );
        assert_eq!(
            select_windows(&first, WINDOWS_ALIAS),
            Some(Selection::Choose)
        );
        for (index, target) in first.iter().enumerate() {
            assert_eq!(target.id, reordered[index].id);
            assert_eq!(target.device, reordered[index].device);
            assert_eq!(
                select_windows(&first, &target.id),
                Some(Selection::Boot(index))
            );
        }
        let disconnected = discover(None, &[2], probe);
        assert_eq!(
            select_windows(&disconnected, WINDOWS_ALIAS),
            Some(Selection::Boot(0))
        );
        assert_eq!(select_windows(&disconnected, &first[0].id), None);
        let none = discover(None, &[], probe);
        assert_eq!(select_windows(&none, WINDOWS_ALIAS), None);
    }

    #[test]
    fn multiple_linux_vendors_and_windows_on_shared_and_dedicated_esp() {
        const GRUB: &str = r"\EFI\Ubuntu\grubx64.efi";
        const SHIM: &str = r"\EFI\Ubuntu\shimx64.efi";
        const SYSTEMD: &str = r"\EFI\systemd\systemd-bootx64.efi";
        const DEBIAN: &str = r"\EFI\debian\grub.efi";
        let group = |handle| match handle {
            1 => Some(volume(
                &[0, 1],
                &["Microsoft", "FurrOS", "BOOT", "Fedora", "Ubuntu", "systemd"],
                &[
                    (WINDOWS_PATH, pe()),
                    (GRUB, pe()),
                    (SHIM, pe()),
                    (SYSTEMD, pe()),
                    (r"\EFI\FurrOS\grubx64.efi", pe()),
                    (r"\EFI\BOOT\grubx64.efi", pe()),
                    (r"\EFI\Fedora\shimx64.efi", pe()),
                    (r"\EFI\Fedora\grubx64.efi", b"truncated".to_vec()),
                ],
            )),
            2 => Some(volume(
                &[1, 1],
                &["debian", "Ubuntu", "..\\EFI"],
                &[(DEBIAN, pe()), (GRUB, pe()), (SHIM, vec![])],
            )),
            _ => None,
        };
        let paths = |targets: &[Target<u8>], volume| {
            targets
                .iter()
                .filter(|t| t.volume == volume)
                .map(|t| t.program.path.clone())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let targets = discover(Some(1), &[2, 1], group);
        assert_eq!(
            paths(&targets, 1),
            [WINDOWS_PATH, SHIM, SYSTEMD].map(String::from).into()
        );
        assert_eq!(paths(&targets, 2), [DEBIAN, GRUB].map(String::from).into());
        assert_eq!(
            targets
                .iter()
                .filter(|t| t.program.kind == Kind::Windows)
                .count(),
            1
        );
        let without_shim = discover(Some(1), &[1], |_| {
            Some(volume(&[0, 1], &["Ubuntu"], &[(GRUB, pe())]))
        });
        assert_eq!(
            targets.iter().find(|t| t.program.path == SHIM).unwrap().id,
            without_shim[0].id
        );
    }

    #[test]
    fn real_fixture_tree_is_only_read() {
        let mut folder = std::env::temp_dir();
        folder.push(format!("furrboot-esp-test-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let names = [
            "EFI/Microsoft/Boot/bootmgfw.efi",
            "EFI/Microsoft/Boot/BCD",
            "EFI/debian/grubx64.efi",
            "EFI/FurrOS/grubx64.efi",
            "loader/furrboot.conf",
            "loader/entries/furros.conf",
        ];
        let payloads = [
            pe(),
            b"Shared BCD".to_vec(),
            pe(),
            pe(),
            b"default furros".to_vec(),
            b"title FurrOS\nlinux /vmlinuz-linux\nfurrboot-kind main\n".to_vec(),
        ];
        for (name, data) in names.iter().zip(&payloads) {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let dirs: Vec<String> = fs::read_dir(folder.join("EFI"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        let found = programs(&dirs, |p| {
            let relative = p.trim_start_matches('\\').replace('\\', "/");
            fs::read(folder.join(PathBuf::from(relative))).is_ok_and(|bytes| image(&bytes))
        });
        let saved: Vec<_> = names
            .iter()
            .map(|name| fs::read(folder.join(name)).unwrap())
            .collect();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(saved, payloads);
        assert_eq!(found.len(), 2);
    }
}
