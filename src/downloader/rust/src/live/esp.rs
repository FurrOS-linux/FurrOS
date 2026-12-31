//! Fixed path for the verified FurrOS loader on the Windows system disk.
//! UEFI 2.11 sections 3 (load options) and 10 (GPT and File Path nodes).
use super::*;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Guid([u8; 16]);
impl Guid {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let id = text
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
            .unwrap_or(text);
        ensure!(
            id.len() == 36
                && id.bytes().enumerate().all(|(i, c)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                }),
            "Invalid partition identifier"
        );
        let digits = id.replace('-', "");
        let n = u128::from_str_radix(&digits, 16)?;
        ensure!(n != 0, "Empty partition identifier");
        Ok(Self(n.to_be_bytes()))
    }
    fn efi_bytes(self) -> [u8; 16] {
        let mut bytes = self.0;
        bytes[..4].reverse();
        bytes[4..6].reverse();
        bytes[6..8].reverse();
        bytes
    }
}
impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Volume {
    volume: String,
    guid: String,
    esp: String,
    unit: u64,
    offset: u64,
    size: u64,
    number: u32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) windows: Guid,
    esp: Guid,
    number: u32,
    start: u64,
    sectors: u64,
    unit: u64,
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Guid, Target)> {
    let v: Volume = serde_json::from_slice(bytes)?;
    let root = v
        .volume
        .strip_prefix(r"\\?\Volume{")
        .and_then(|s| s.strip_suffix(r"}\"))
        .filter(|v| v.len() == 36)
        .context("Not an ESP volume")?;
    let volume = Guid::parse(root)?;
    let windows = Guid::parse(&v.guid)?;
    let esp = Guid::parse(&v.esp)?;
    ensure!(
        windows != esp
            && v.number != 0
            && matches!(v.unit, 512 | 4096)
            && v.offset > 0
            && v.size > 0
            && v.offset.checked_add(v.size).is_some()
            && v.offset.is_multiple_of(v.unit)
            && v.size.is_multiple_of(v.unit),
        "Invalid EFI partition geometry"
    );
    Ok((
        volume,
        Target {
            windows,
            esp,
            number: v.number,
            start: v.offset / v.unit,
            sectors: v.size / v.unit,
            unit: v.unit,
        },
    ))
}

fn text(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
impl Target {
    pub(super) fn option(&self) -> Vec<u8> {
        self.option_in(EFI_DIR)
    }

    pub(super) fn option_in(&self, dir: &str) -> Vec<u8> {
        // EFI_LOAD_OPTION, one GPT disk partition, one file, end of path.
        let name = text(&format!(r"\EFI\{dir}\live.efi"));
        let mut path = vec![4, 1, 42, 0];
        path.extend(self.number.to_le_bytes());
        path.extend(self.start.to_le_bytes());
        path.extend(self.sectors.to_le_bytes());
        path.extend(self.esp.efi_bytes());
        path.extend([2, 2, 4, 4]);
        path.extend((name.len() as u16 + 4).to_le_bytes());
        path.extend(name);
        path.extend([0x7f, 0xff, 4, 0]);
        let mut out = 1u32.to_le_bytes().to_vec();
        out.extend((path.len() as u16).to_le_bytes());
        out.extend(text("FurrOS Installer"));
        out.extend(path);
        out
    }
}
