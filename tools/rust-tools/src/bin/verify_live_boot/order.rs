//! Archiso copies EFI/BOOT recursively. The host filesystem can enumerate
//! IA32 before x64, which changes FAT allocation even for identical binaries.
//! Only handle the fresh, contiguous, two-loader layout produced by Archiso.
//! No filesystem mounting, input device writes or executable patching.
use super::headers;
use anyhow::{ensure, Result};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const SECTOR: usize = 512;
const LAST: u32 = 0x0fff_ffff;
const FIRST: usize = 5;
const IA: &[u8] = b"BOOTIA32EFI";
const X64: &[u8] = b"BOOTX64 EFI";

fn word(d: &[u8], pos: usize) -> usize {
    u16::from_le_bytes([d[pos], d[pos + 1]]) as usize
}
fn number(d: &[u8], pos: usize) -> usize {
    word(d, pos) | word(d, pos + 2) << 16
}
fn clusters(entry: &[u8], start: usize) -> Result<usize> {
    let size = number(entry, 28);
    ensure!(
        entry[11] == 32
            && word(entry, 20) == 0
            && word(entry, 26) == start
            && size >= SECTOR
            && size <= 4 * 1024 * 1024
            && size % SECTOR == 0,
        "Expected a contiguous, sector-aligned Archiso boot file"
    );
    Ok(size / SECTOR)
}

// Pin physical allocation to the first Beta 5 media. This is separate from
// visible menu ordering, which comes from sort-key inside the files.
const MENU: [&str; 10] = [
    "07-archiso-linux-ia32.conf",
    "03-archiso-memtest86+x64.conf",
    "02-archiso-speech-linux.conf",
    "04-archiso-linux-safe.conf",
    "05-archiso-linux-console.conf",
    "03-archiso-linux-software.conf",
    "01-archiso-linux.conf",
    "08-archiso-linux-ia32-lts.conf",
    "03-archiso-memtest86+IA32.conf",
    "06-archiso-linux-lts.conf",
];
fn alias_sum(alias: &[u8]) -> u8 {
    alias
        .iter()
        .fold(0u8, |s, &b| s.rotate_right(1).wrapping_add(b))
}
fn long_name(slots: &[u8], sum: u8) -> Result<String> {
    ensure!(matches!(slots.len(), 64 | 96), "Unexpected long name size");
    let mut name = String::new();
    let mut ended = false;
    for (n, item) in slots.chunks_exact(32).rev().enumerate() {
        let last = (n + 1) * 32 == slots.len();
        ensure!(
            item[0] == ((n + 1) as u8 | if last { 0x40 } else { 0 })
                && item[11] == 15
                && item[12] == 0
                && item[13] == sum
                && word(item, 26) == 0,
            "Unexpected EFI menu long name"
        );
        for pos in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30] {
            match (ended, word(item, pos)) {
                (false, 0) => ended = true,
                (true, 65535) => (),
                (false, c @ 33..=126) => name.push(c as u8 as char),
                _ => anyhow::bail!("Invalid boot menu filename"),
            }
        }
    }
    Ok(name)
}

// Only accept the known loader/entries layout (10 one-cluster files, with
// a 3-cluster directory). Never move files outside this range or interpret
// arbitrary partition data as writable addresses.
fn order_menu(d: &mut [u8], root: usize, base: usize) -> Result<bool> {
    let loader = root + (base - 2) * SECTOR;
    let first = loader + 2 * SECTOR;
    let mut area = vec![];
    ensure!(
        first + 13 * SECTOR <= d.len() && 4 * (base + 15) <= (root - 32 * SECTOR) / 2,
        "Truncated EFI menu"
    );
    let fat = &d[32 * SECTOR..];
    let last = LAST as usize;
    for (pos, name, start) in [
        (root + 64, b"LOADER     ", base),
        (loader + 128, b"ENTRIES    ", base + 2),
    ] {
        ensure!(
            &d[pos..pos + 11] == name
                && d[pos + 11] == 16
                && word(d, pos + 20) == 0
                && word(d, pos + 26) == start,
            "Unexpected Archiso menu directory"
        );
    }
    for i in base..base + 15 {
        let next = if i == base + 2 {
            base + 13
        } else if i == base + 13 {
            base + 14
        } else {
            last
        };
        ensure!(number(fat, i * 4) == next, "Unexpected EFI menu allocation");
    }
    let blocks = [first, first + 11 * SECTOR, first + 12 * SECTOR];
    for start in blocks {
        area.extend_from_slice(&d[start..start + SECTOR]);
    }
    let mut records = std::collections::BTreeMap::new();
    let mut from = 64;
    let mut aliases = std::collections::BTreeSet::new();
    for pos in (64..area.len()).step_by(32) {
        let row = &area[pos..pos + 32];
        if row[0] == 0 {
            break;
        }
        if row[11] == 15 {
            continue;
        }
        let n = records.len();
        ensure!(
            n < MENU.len()
                && row[11] == 32
                && word(row, 20) == 0
                && word(row, 26) == base + 3 + n
                && (1..=SECTOR).contains(&number(row, 28)),
            "Unexpected EFI configuration file"
        );
        let name = long_name(&area[from..pos], alias_sum(&row[..11]))?;
        ensure!(
            MENU.contains(&name.as_str())
                && row[0..2] == name.as_bytes()[..2]
                && &row[2..7] == b"-ARC~"
                && (b'1'..=b'3').contains(&row[7])
                && &row[8..11] == b"CON"
                && aliases.insert(row[..11].to_vec()),
            "Unexpected EFI menu alias"
        );
        let content = first + (n + 1) * SECTOR;
        let record = (
            area[from..pos + 32].to_vec(),
            d[content..content + SECTOR].to_vec(),
        );
        ensure!(
            records.insert(name, record).is_none(),
            "Repeated EFI menu file"
        );
        from = pos + 32;
    }
    ensure!(
        records.len() == MENU.len() && area[from..].iter().all(|v| *v == 0),
        "Invalid EFI menu inventory"
    );
    let mut next = 64;
    let mut instance = b'1';
    let mut changed = false;
    for (i, key) in MENU.iter().enumerate() {
        let (mut slots, content) = records.remove(*key).unwrap();
        let size = slots.len();
        let (lfn, row) = slots.split_at_mut(size - 32);
        row[7] = if key.starts_with("03-") {
            instance += 1;
            instance - 1
        } else {
            b'1'
        };
        row[26..28].copy_from_slice(&((base + 3 + i) as u16).to_le_bytes());
        let sum = alias_sum(&row[..11]);
        for slot in lfn.chunks_exact_mut(32) {
            slot[13] = sum;
        }
        let start = first + (i + 1) * SECTOR;
        changed |= d[start..start + SECTOR] != content || area[next..next + size] != slots;
        d[start..start + SECTOR].copy_from_slice(&content);
        area[next..next + size].copy_from_slice(&slots);
        next += size;
    }
    for (pos, src) in blocks.into_iter().zip(area.chunks_exact(SECTOR)) {
        d[pos..pos + SECTOR].copy_from_slice(src);
    }
    Ok(changed)
}

fn order(d: &mut [u8]) -> Result<bool> {
    ensure!(
        d.len() >= SECTOR
            && &d[82..90] == b"FAT32   "
            && d[510..512] == [0x55, 0xaa]
            && word(d, 11) == SECTOR
            && d[13] == 1
            && word(d, 14) == 32
            && d[16] == 2
            && number(d, 44) == 2,
        "Expected Archiso FAT32 geometry"
    );
    let offset = 32 * SECTOR;
    let sectors = number(d, 36);
    ensure!(
        (128..=8192).contains(&sectors),
        "Invalid EFI allocation table size"
    );
    let length = sectors * SECTOR;
    let root = offset + length * 2;
    let boot = root + 2 * SECTOR;
    let data = boot + SECTOR;
    ensure!(data <= d.len(), "Truncated EFI volume");
    let fat = &d[offset..offset + length];
    ensure!(
        fat == &d[offset + length..root],
        "EFI allocation tables disagree"
    );
    for (pos, name, start) in [
        (root + 32, b"EFI        ", 3),
        (root + SECTOR + 64, b"BOOT       ", 4),
    ] {
        ensure!(
            &d[pos..pos + 11] == name
                && d[pos + 11] == 16
                && word(d, pos + 20) == 0
                && word(d, pos + 26) == start
                && number(fat, 4 * start) == LAST as usize,
            "Unexpected EFI directory layout"
        );
    }
    let entries = &d[boot + 64..data];
    let reverse = entries.starts_with(IA);
    let (a, b, lfn) = if reverse { (0, 64, 32) } else { (32, 64, 0) };
    ensure!(
        entries[96..].iter().all(|v| *v == 0)
            && entries[lfn] == 0x41
            && entries[lfn + 11] == 15
            && entries[lfn + 13] == 0x1d
            && &entries[a..a + 11] == if reverse { IA } else { X64 }
            && &entries[b..b + 11] == if reverse { X64 } else { IA },
        "Unexpected EFI/BOOT entries or aliases"
    );
    let na = clusters(&entries[a..a + 32], FIRST)?;
    let nb = clusters(&entries[b..b + 32], FIRST + na)?;
    let end = FIRST + na + nb;
    let limit = data + (na + nb) * SECTOR;
    ensure!(
        limit <= d.len() && end * 4 <= length && end <= u16::MAX as usize,
        "EFI files exceed the verified volume"
    );
    for i in FIRST..end {
        let expected = if i + 1 == FIRST + na || i + 1 == end {
            LAST as usize
        } else {
            i + 1
        };
        ensure!(number(fat, 4 * i) == expected, "Fragmented EFI boot files");
    }
    let middle = data + na * SECTOR;
    headers::efi(&d[data..middle], if reverse { 0x014c } else { 0x8664 })?;
    headers::efi(&d[middle..limit], if reverse { 0x8664 } else { 0x014c })?;
    let menu_changed = order_menu(d, root, end)?;
    if !reverse {
        return Ok(menu_changed);
    }
    // Keep the mixed-case long filename together with its short entry.
    d[boot + 64..boot + 160].rotate_left(32);
    d[boot + 96 + 26..boot + 96 + 28].copy_from_slice(&(FIRST as u16).to_le_bytes());
    d[boot + 128 + 26..boot + 128 + 28].copy_from_slice(&((FIRST + nb) as u16).to_le_bytes());
    d[data..limit].rotate_left(na * SECTOR);
    for f in [offset, offset + length] {
        let old = f + 4 * (FIRST + na - 1);
        let new = f + 4 * (FIRST + nb - 1);
        d[old..old + 4].copy_from_slice(&((FIRST + na) as u32).to_le_bytes());
        d[new..new + 4].copy_from_slice(&LAST.to_le_bytes());
    }
    Ok(true)
}

// Only the explicit build step may replace an unsigned regular file. The
// usual verifier remains read-only. Compare both PE files with ISO9660 next.
pub fn normalize(path: &Path, layout: &headers::Layout) -> Result<()> {
    ensure!(
        path.extension().is_some_and(|s| s == "iso")
            && path.symlink_metadata()?.is_file()
            && !path.with_extension("iso.sig").try_exists()?
            && !path.with_extension("iso.sha256").try_exists()?,
        "Order the EFI files before calculating checksums or signing"
    );
    let mut iso = File::open(path)?;
    let meta = iso.metadata()?;
    ensure!(
        meta.is_file() && layout.efi_size >= 512,
        "Expected a regular ISO"
    );
    let mut buf = vec![0; layout.efi_size.min(16 * 1024 * 1024) as usize];
    iso.seek(SeekFrom::Start(layout.efi_offset))?;
    iso.read_exact(&mut buf)?;
    if order(&mut buf)? {
        ensure!(!order(&mut buf)?, "EFI order did not converge");
        let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        iso.rewind()?;
        ensure!(
            std::io::copy(&mut iso, &mut out)? == meta.len(),
            "Incomplete build copy"
        );
        out.seek(SeekFrom::Start(layout.efi_offset))?;
        out.write_all(&buf)?;
        out.as_file().set_permissions(meta.permissions())?;
        out.as_file().sync_all()?;
        ensure!(
            fs::metadata(path)?.len() == meta.len()
                && fs::metadata(path)?.modified()? == meta.modified()?,
            "ISO changed"
        );
        out.persist(path)?;
        println!("Ordered boot files and menu entries in the appended EFI partition");
    } else {
        println!("EFI files already in the published order");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const OFFSET: usize = 32 * SECTOR;
    const FAT: usize = 128 * SECTOR;
    const ROOT: usize = OFFSET + 2 * FAT;
    const BOOT: usize = ROOT + 2 * SECTOR;
    const DATA: usize = BOOT + SECTOR;

    fn fixture_menu(d: &mut [u8], reverse: bool) {
        const BASE: usize = 8;
        let loader = ROOT + (BASE - 2) * SECTOR;
        let first = loader + 2 * SECTOR;
        for (pos, name, start) in [
            (ROOT + 64, b"LOADER     ", BASE),
            (loader + 128, b"ENTRIES    ", BASE + 2),
        ] {
            d[pos..pos + 11].copy_from_slice(name);
            d[pos + 11] = 16;
            d[pos + 26] = start as u8;
        }
        for i in BASE..BASE + 15 {
            let v = if i == BASE + 2 {
                BASE as u32 + 13
            } else if i == BASE + 13 {
                BASE as u32 + 14
            } else {
                LAST
            };
            d[OFFSET + 4 * i..OFFSET + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        let mut area = vec![0u8; 3 * SECTOR];
        let mut pos = 64;
        let mut alias = b'1';
        let mut names = MENU;
        if reverse {
            names.reverse();
        }
        for (i, key) in names.iter().enumerate() {
            let mut short = *b"01-ARC~1CON";
            short[..2].copy_from_slice(&key.as_bytes()[..2]);
            if key.starts_with("03-") {
                short[7] = alias;
                alias += 1;
            }
            let n = key.len().div_ceil(13);
            let mut utf = key.encode_utf16().collect::<Vec<_>>();
            if utf.len() < n * 13 {
                utf.push(0);
            }
            utf.resize(n * 13, 65535);
            for j in (0..n).rev() {
                area[pos] = (j + 1) as u8 | if j + 1 == n { 0x40 } else { 0 };
                area[pos + 11] = 15;
                area[pos + 13] = alias_sum(&short);
                for (idx, p) in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30]
                    .iter()
                    .enumerate()
                {
                    area[pos + p..pos + p + 2].copy_from_slice(&utf[j * 13 + idx].to_le_bytes());
                }
                pos += 32;
            }
            area[pos..pos + 11].copy_from_slice(&short);
            area[pos + 11] = 32;
            area[pos + 26] = (BASE + i + 3) as u8;
            area[pos + 28] = key.len() as u8;
            let file = first + (i + 1) * SECTOR;
            d[file..file + key.len()].copy_from_slice(key.as_bytes());
            pos += 32;
        }
        for (block, src) in [0, 11, 12].into_iter().zip(area.chunks_exact(SECTOR)) {
            let off = first + block * SECTOR;
            d[off..off + SECTOR].copy_from_slice(src);
        }
    }

    fn volume(reverse: bool) -> Vec<u8> {
        let mut d = vec![0; DATA + SECTOR * 18];
        d[82..90].copy_from_slice(b"FAT32   ");
        d[510..512].copy_from_slice(&[0x55, 0xaa]);
        d[12..17].copy_from_slice(&[2, 1, 32, 0, 2]);
        d[44] = 2;
        d[36] = 128;
        for (pos, name, start) in [
            (ROOT + 32, b"EFI        ", 3),
            (ROOT + SECTOR + 64, b"BOOT       ", 4),
        ] {
            d[pos..pos + 11].copy_from_slice(name);
            d[pos + 11] = 16;
            d[pos + 26] = start;
        }
        let (ia, x64) = if reverse {
            (BOOT + 64, BOOT + 128)
        } else {
            (BOOT + 128, BOOT + 96)
        };
        d[x64 - 32] = 0x41;
        d[x64 - 32 + 11] = 15;
        d[x64 - 32 + 13] = 0x1d;
        let mut cluster = FIRST;
        let mut entries = [(ia, IA, 1, 0x14cu16), (x64, X64, 2, 0x8664u16)];
        entries.sort_by_key(|row| row.0);
        for (pos, name, size, machine) in entries {
            d[pos..pos + 11].copy_from_slice(name);
            d[pos + 11] = 32;
            d[pos + 26] = cluster as u8;
            d[pos + 28..pos + 32].copy_from_slice(&((size * SECTOR) as u32).to_le_bytes());
            let start = DATA + (cluster - FIRST) * SECTOR;
            d[start..start + 2].copy_from_slice(b"MZ");
            d[start + 60] = 64;
            d[start + 64..start + 66].copy_from_slice(b"PE");
            d[start + 68..start + 70].copy_from_slice(&machine.to_le_bytes());
            d[start + size * SECTOR - 1] = size as u8;
            for i in cluster..cluster + size {
                let v = if i + 1 == cluster + size {
                    LAST
                } else {
                    (i + 1) as u32
                };
                d[OFFSET + 4 * i..OFFSET + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
            }
            cluster += size;
        }
        for i in 2..FIRST {
            d[OFFSET + 4 * i..OFFSET + 4 * i + 4].copy_from_slice(&LAST.to_le_bytes());
        }
        fixture_menu(&mut d, reverse);
        d.copy_within(OFFSET..OFFSET + FAT, OFFSET + FAT);
        d
    }
    #[test]
    fn both_build_hosts_produce_identical_bytes() {
        let mut a = volume(true);
        let b = volume(false);
        assert!(order(&mut a).unwrap());
        assert_eq!(a, b);
        assert!(!order(&mut a).unwrap());
        assert_eq!(a, b);
    }

    #[test]
    fn malformed_or_extra_files_are_never_reordered() {
        let mut menu = volume(false);
        menu[DATA + 5 * SECTOR + 64 + 13] ^= 1;
        assert!(order(&mut menu).is_err());
        for pos in [
            13,
            ROOT + 32,
            BOOT + 160,
            OFFSET + FAT + 4 * 5,
            BOOT + 96 + 13,
            DATA + 68,
            DATA + SECTOR,
        ] {
            let mut d = volume(true);
            d[pos] ^= 1;
            let orig = d.clone();
            assert!(order(&mut d).is_err());
            assert_eq!(d, orig);
        }
        let mut short = volume(true);
        short.pop();
        assert!(order(&mut short).is_err());
    }

    #[test]
    fn keep_checked_and_signed_images_immutable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.iso");
        let orig = volume(true);
        fs::write(&path, &orig).unwrap();
        let layout = headers::Layout {
            uuid: String::new(),
            efi_offset: 0,
            efi_size: orig.len() as u64,
        };
        for ext in ["iso.sha256", "iso.sig"] {
            let guard = path.with_extension(ext);
            fs::write(&guard, b"present").unwrap();
            assert!(normalize(&path, &layout).is_err());
            assert_eq!(fs::read(&path).unwrap(), orig);
            fs::remove_file(guard).unwrap();
        }
        normalize(&path, &layout).unwrap();
        assert_eq!(fs::read(path).unwrap(), volume(false));
    }
}
