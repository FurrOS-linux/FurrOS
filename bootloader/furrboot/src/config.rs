//! Settings and boot entries.
//!
//! EFI boot manager discovery scans readable partitions. FurrBoot reads its configuration and
//! Boot Loader Specification entries from its own partition in
//! `\loader\entries\*.conf` on the same partition, written by `furrboot-update`:
//!
//! ```text
//! title    FurrOS
//! linux    /vmlinuz-linux-cachyos
//! initrd   /initramfs-linux-cachyos.img
//! options  root=UUID=... rw quiet splash
//! sort-key 10
//! furrboot-kind      main            # main | kernel | safe | snapshot
//! furrboot-subtitle  ядро CachyOS · KDE Plasma
//! furrboot-when      для игр и рабочего стола
//! furrboot-date      2026-11-10 21:40   # snapshots, local time
//! furrboot-tag       update             # update | install | important
//! furrboot-kernel    linux-cachyos
//! furrboot-type      автоматический (snap-pac)
//! ```

use crate::chainload::{self, Selection, Target, Volume};
use crate::i18n::Lang;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uefi::fs::FileSystem;
use uefi::proto::device_path::media::HardDrive;
use uefi::proto::media::file::{File, FileAttribute, FileMode, FileSystemInfo, FileType};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::{boot, CString16, Handle};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Main, Kernel, Safe, Snapshot }

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Stamp { pub y: u16, pub mo: u8, pub d: u8, pub h: u8, pub mi: u8 }

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub linux: String,
    pub initrd: Vec<String>,
    pub options: String,
    pub sort: String,
    pub subtitle: String,
    pub when: String,
    pub date: Option<Stamp>,
    pub tag: String,
    pub kernel: String,
    pub typ: String,
    /// file name in \loader\entries (with the boot counter, if any)
    pub file: String,
    /// boot counting (https://systemd.io/AUTOMATIC_BOOT_ASSESSMENT/): `name+LEFT-DONE.conf`
    pub tries_left: Option<u32>,
    pub tries_done: u32,
    /// `furrboot-volume <GPT partition GUID>`: the kernel and initrd are on that partition (FurrOS Btrfs, read
    /// through the efifs driver) instead of the one holding the entries
    pub part: String,
    pub volume: Option<Handle>,
}

impl Entry {
    /// The main card shows the OS title. In the kernel picker use its kernel subtitle.
    pub fn kernel_title(&self) -> &str {
        if self.kind == Kind::Main && self.title == "FurrOS" && !self.subtitle.is_empty() && !self.when.is_empty() {
            &self.subtitle
        } else {
            &self.title
        }
    }

    /// Ran out of tries: it failed to boot several times in a row.
    pub fn bad(&self) -> bool { self.tries_left == Some(0) }
}

/// `furros+2-1` -> ("furros", Some(2), 1); `furros` -> ("furros", None, 0). Same rules as systemd-bless-boot:
/// "+LEFT", optionally "-DONE", at the end of the name.
pub fn split_counter(stem: &str) -> (&str, Option<u32>, u32) {
    if let Some(p) = stem.rfind('+') {
        let tail = &stem[p + 1..];
        let (l, d) = tail.split_once('-').unwrap_or((tail, "0"));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if digits(l) && digits(d) {
            if let (Ok(l), Ok(d)) = (l.parse(), d.parse()) { return (&stem[..p], Some(l), d); }
        }
    }
    (stem, None, 0)
}

pub struct Config {
    pub timeout: u32,
    pub default: String,
    pub lang: Lang,
    pub theme: String,
    pub tz_offset: i32, // minutes to add to the firmware clock to get local time
    /// boot the default entry without showing the menu (LoaderConfigTimeout 0 / menu-hidden)
    pub instant: bool,
    /// `resolution 1366x768` in furrboot.conf: use exactly this screen mode if the firmware has it
    pub resolution: Option<(usize, usize)>,
    /// `season auto|on|off`: the New Year look (snow, a garland), by default 15 December .. 15 January
    pub season: u8,
    /// external boot manager selected through the Boot Loader Interface
    pub boot_external: Option<BootExternal>,
    pub entries: Vec<Entry>,
    /// partition holding furrboot.conf and the kernels
    pub volume: Option<Handle>,
    /// partitions holding \EFI\Microsoft\Boot\bootmgfw.efi
    pub windows: Vec<Target<Handle>>,
    pub other_linux: Vec<Target<Handle>>,
    /// things worth showing on the F12 screen
    pub notes: Vec<String>,
    /// entries left out because their partition could not be read (the fs driver did not start)
    pub unreadable: usize,
}

#[derive(Clone, Copy)]
pub enum BootExternal {
    Windows(Selection),
    Linux(usize),
}

fn path(s: &str) -> Option<CString16> { CString16::try_from(s.replace('/', "\\").as_str()).ok() }

fn open_fs(h: Handle) -> Option<FileSystem> {
    boot::open_protocol_exclusive::<SimpleFileSystem>(h).ok().map(FileSystem::new)
}

fn read_text(fs: &mut FileSystem, p: &str) -> Option<String> {
    let p = path(p)?;
    fs.read_to_string(p.as_ref()).ok()
}

fn probe_volume(h: Handle) -> Option<Volume> {
    use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams};

    // Keep firmware and filesystem drivers attached while reading the ESP.
    let mut protocol = unsafe {
        boot::open_protocol::<SimpleFileSystem>(
            OpenProtocolParams { handle: h, agent: boot::image_handle(), controller: None },
            OpenProtocolAttributes::GetProtocol,
        )
    }.ok()?;
    let mut root = protocol.open_volume().ok()?;
    let mut fs = FileSystem::new(protocol);
    let dirs = fs.read_dir(path(r"\EFI")?.as_ref()).ok().into_iter()
        .flatten()
        .map_while(Result::ok)
        .filter(|f| f.is_directory())
        .map(|f| f.file_name().to_string())
        .collect::<Vec<_>>();
    let programs = chainload::programs(&dirs, |filename| {
        let Some(p) = path(filename) else { return false };
        let Ok(file) = root.open(p.as_ref(), FileMode::Read, FileAttribute::empty()) else { return false };
        let Ok(FileType::Regular(mut file)) = file.into_type() else { return false };
        chainload::is_efi_application(|pos, buffer| {
            file.set_position(pos).is_ok() && file.read(buffer).is_ok_and(|n| n == buffer.len())
        })
    });
    if programs.is_empty() {
        return None;
    }
    let dp = device_path(h)?;
    let partition_number = dp.node_iter()
        .find_map(|node| <&HardDrive>::try_from(node).ok())
        .map(HardDrive::partition_number)
        .filter(|number| *number > 0);
    let volume_label = root.get_boxed_info::<FileSystemInfo>().ok()
        .map(|info| info.volume_label().to_string());
    let text = dp.to_string();
    let disk = text.split("/HD(").next().unwrap_or(&text);
    let short = disk.rsplitn(3, '/').take(2).collect::<Vec<_>>();
    let device = short.into_iter().rev().collect::<Vec<_>>().join("/");
    Some(Volume {
        path: dp.as_bytes().to_vec(), partition: part_guid(h), partition_number, volume_label,
        device, programs,
    })
}

fn parse_stamp(s: &str) -> Option<Stamp> {
    // "2026-11-10 21:40"
    let (d, t) = s.trim().split_once(' ').unwrap_or((s.trim(), "00:00"));
    let mut dp = d.split('-');
    let mut tp = t.split(':');
    Some(Stamp {
        y: dp.next()?.parse().ok()?,
        mo: dp.next()?.parse().ok()?,
        d: dp.next()?.parse().ok()?,
        h: tp.next().unwrap_or("0").parse().ok()?,
        mi: tp.next().unwrap_or("0").parse().ok()?,
    })
}

fn kv(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') { return None; }
    match line.find(|c: char| c.is_whitespace()) {
        Some(i) => Some((&line[..i], line[i..].trim())),
        None => Some((line, "")),
    }
}

fn parse_entry(file: &str, text: &str) -> Option<Entry> {
    let (id, tries_left, tries_done) = split_counter(file.trim_end_matches(".conf"));
    let mut e = Entry {
        file: file.into(), tries_left, tries_done, part: String::new(), volume: None,
        id: id.into(), title: String::new(), kind: Kind::Kernel, linux: String::new(), initrd: Vec::new(), options: String::new(),
        sort: String::new(), subtitle: String::new(), when: String::new(), date: None, tag: String::new(), kernel: String::new(), typ: String::new(),
    };
    for line in text.lines() {
        let Some((k, v)) = kv(line) else { continue };
        match k {
            "title" => e.title = v.into(),
            "linux" => e.linux = v.into(),
            "initrd" => e.initrd.push(v.into()),
            "options" => { if !e.options.is_empty() { e.options.push(' '); } e.options.push_str(v); }
            "sort-key" => e.sort = v.into(),
            "furrboot-kind" => e.kind = match v { "main" => Kind::Main, "safe" => Kind::Safe, "snapshot" => Kind::Snapshot, _ => Kind::Kernel },
            "furrboot-subtitle" => e.subtitle = v.into(),
            "furrboot-when" => e.when = v.into(),
            "furrboot-date" => e.date = parse_stamp(v),
            "furrboot-tag" => e.tag = v.into(),
            "furrboot-kernel" => e.kernel = v.into(),
            "furrboot-type" => e.typ = v.into(),
            "furrboot-volume" => e.part = v.to_ascii_lowercase(),
            _ => {}
        }
    }
    if e.linux.is_empty() { return None; }
    if e.title.is_empty() { e.title = id.into(); }
    Some(e)
}

pub fn load() -> Config {
    let mut cfg = Config {
        timeout: 10, default: String::new(), lang: Lang::Ru, theme: "comic".into(), tz_offset: 0, instant: false, boot_external: None, resolution: None, season: 0,
        entries: Vec::new(), volume: None, windows: Vec::new(), other_linux: Vec::new(), notes: Vec::new(), unreadable: 0,
    };
    let handles = boot::find_handles::<SimpleFileSystem>().unwrap_or_default();
    // Load menu configuration from the volume that supplied this EFI program.
    let own = boot::open_protocol_exclusive::<uefi::proto::loaded_image::LoadedImage>(boot::image_handle())
        .ok().and_then(|li| li.device());
    (cfg.windows, cfg.other_linux) = chainload::discover(own, &handles, probe_volume)
        .into_iter()
        .partition(|target| target.program.kind == chainload::Kind::Windows);
    for h in own.into_iter() {
        let Some(mut fs) = open_fs(h) else { continue };
        let Some(text) = read_text(&mut fs, "\\loader\\furrboot.conf") else { continue };
        cfg.volume = Some(h);
        for line in text.lines() {
            let Some((k, v)) = kv(line) else { continue };
            match k {
                "timeout" => cfg.timeout = v.parse().unwrap_or(10),
                "default" => cfg.default = v.into(),
                "lang" => cfg.lang = Lang::from_code(v),
                "theme" => cfg.theme = v.into(),
                "tz-offset" => cfg.tz_offset = v.parse().unwrap_or(0),
                "season" => cfg.season = match v { "on" => 2, "off" => 1, _ => 0 },
                "resolution" => cfg.resolution = v.split_once('x').and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?))),
                _ => {}
            }
        }
        // entries
        if let Some(p) = path("\\loader\\entries") {
            if let Ok(dir) = fs.read_dir(p.as_ref()) {
                for info in dir.map_while(Result::ok) {
                    let name = info.file_name().to_string();
                    if !name.ends_with(".conf") || info.is_directory() { continue; }
                    if let Some(text) = read_text(&mut fs, &alloc::format!("\\loader\\entries\\{name}")) {
                        let Some(e) = parse_entry(&name, &text) else { continue };
                        // the same entry twice (a rename cut short by a power loss): keep the one with fewer tries left
                        match cfg.entries.iter_mut().find(|x| x.id == e.id) {
                            Some(x) => if e.tries_left.unwrap_or(u32::MAX) < x.tries_left.unwrap_or(u32::MAX) { *x = e; },
                            None => cfg.entries.push(e),
                        }
                    }
                }
            }
        }
    }
    // entries on another partition: find it among the readable ones; one that can't be read is left out
    // (no file-system driver, or the partition is gone) and said so on the F12 screen
    if cfg.entries.iter().any(|e| !e.part.is_empty()) {
        let parts: Vec<(String, Handle)> = handles.iter()
            .copied()
            .filter(|&h| cfg.volume.is_some_and(|volume| same_disk(volume, h)))
            .filter_map(|h| part_guid(h).map(|g| (g, h)))
            .collect();
        for e in cfg.entries.iter_mut().filter(|e| !e.part.is_empty()) {
            let mut matching = parts.iter().filter(|(g, _)| *g == e.part);
            let volume = matching.next().map(|(_, h)| *h);
            e.volume = if matching.next().is_none() { volume } else { None };
        }
        let missing = cfg.entries.iter().filter(|e| !e.part.is_empty() && e.volume.is_none()).count();
        if missing > 0 {
            cfg.notes.push(alloc::format!("{missing} entries skipped: partition missing, unreadable or ambiguous"));
            cfg.unreadable = missing;
        }
        cfg.entries.retain(|e| e.part.is_empty() || e.volume.is_some());
    }
    // stable order: entries that failed to boot go last, then sort-key, then newest snapshots first
    cfg.entries.sort_by(|a, b| a.bad().cmp(&b.bad()).then(match (a.kind, b.kind) {
        (Kind::Snapshot, Kind::Snapshot) => b.date.cmp(&a.date),
        _ => a.sort.cmp(&b.sort).then(a.id.cmp(&b.id)),
    }));
    cfg
}

impl Config {
    /// What the countdown starts: the default entry, unless it used up its boot tries (failed several times in a
    /// row); then the next kernel that still works — the spare one, like systemd-boot does.
    pub fn main_entry(&self) -> Option<&Entry> {
        let ok = |e: &&Entry| !e.bad();
        self.entries.iter().filter(ok).find(|e| e.id == self.default)
            .or_else(|| self.entries.iter().filter(ok).find(|e| e.kind == Kind::Main))
            .or_else(|| self.entries.iter().filter(ok).find(|e| e.kind == Kind::Kernel))
            .or_else(|| self.entries.iter().find(|e| e.id == self.default))
            .or_else(|| self.entries.iter().find(|e| e.kind == Kind::Main))
            .or_else(|| self.entries.iter().find(|e| e.kind == Kind::Kernel))
    }
    pub fn of(&self, k: Kind) -> Vec<&Entry> { self.entries.iter().filter(|e| e.kind == k).collect() }
    pub fn kernels(&self) -> Vec<&Entry> { self.entries.iter().filter(|e| matches!(e.kind, Kind::Main | Kind::Kernel)).collect() }
}

fn device_path(h: Handle) -> Option<boot::ScopedProtocol<uefi::proto::device_path::DevicePath>> {
    use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams};
    use uefi::proto::device_path::DevicePath;
    // GET_PROTOCOL: an exclusive open would disconnect the drivers using this device path
    unsafe {
        boot::open_protocol::<DevicePath>(
            OpenProtocolParams { handle: h, agent: boot::image_handle(), controller: None },
            OpenProtocolAttributes::GetProtocol,
        )
    }.ok()
}

fn same_disk(first: Handle, second: Handle) -> bool {
    use uefi::proto::device_path::media::HardDrive;
    if first == second {
        return true;
    }
    let (Some(a), Some(b)) = (device_path(first), device_path(second)) else { return false; };
    let prefix = |dp: &uefi::proto::device_path::DevicePath| {
        dp.node_iter().position(|node| <&HardDrive>::try_from(node).is_ok())
    };
    let (Some(left), Some(right)) = (prefix(&a), prefix(&b)) else { return false; };
    left != 0 && left == right && a.node_iter().take(left).eq(b.node_iter().take(right))
}

/// GPT partition GUID of a partition handle (lowercase), from the HardDrive node of its device path.
fn part_guid(h: Handle) -> Option<String> {
    use uefi::proto::device_path::media::{HardDrive, PartitionSignature};
    let dp = device_path(h)?;
    for node in dp.node_iter() {
        if let Ok(hd) = <&HardDrive>::try_from(node) {
            if let PartitionSignature::Guid(g) = hd.partition_signature() { return Some(alloc::format!("{g}").to_ascii_lowercase()); }
        }
    }
    None
}

/// Fixed size and bounded memory. Never parse an arbitrary image file in firmware.
pub fn sprite(volume: Option<Handle>, slot: usize, scale: f32) -> Option<crate::gfx::Image> {
    let names = ["sprite-main.rgba", "sprite-snapshots.rgba", "sprite-windows.rgba",
                 "sprite-safe.rgba", "sprite-kernels.rgba", "sprite-linux.rgba"];
    let mut fs = open_fs(volume?)?;
    let p = path(&alloc::format!(r"\loader\{}", names.get(slot)?))?;
    const LEN: usize = 512 * 512 * 4;
    let len = match fs.metadata(p.as_ref()) {
        Ok(meta) => meta.file_size(),
        Err(_) => {
            let config = read_text(&mut fs, r"\loader\furrboot.conf")?;
            let key = ["art-main", "art-snapshots", "art-windows", "art-safe", "art-kernels", "art-linux"][slot];
            let art = config.lines().filter_map(kv).filter(|(k,_)| *k == key).last()?.1;
            let source: &[u8] = match art {
                "none" => return Some(crate::gfx::Image { w: 0, h: 0, px: Vec::new() }),
                "mimi" => include_bytes!("../assets/mimi.qoi"),
                "lapa" => include_bytes!("../assets/lapa.qoi"),
                "velvet" => include_bytes!("../assets/velvet.qoi"),
                "velvet-2" => include_bytes!("../assets/velvet-2.qoi"),
                "pixie" => include_bytes!("../assets/pixie_lying.qoi"),
                "danyok" => include_bytes!("../assets/danyok.qoi"),
                "danyok-sketch" => include_bytes!("../assets/danyok_sketch.qoi"),
                _ => return None,
            };
            let img = crate::qoi::decode(source)?;
            let factor = (512.0 * scale).clamp(1.0, 768.0) / img.w.max(img.h) as f32;
            return Some(img.scaled((img.w as f32 * factor) as usize, (img.h as f32 * factor) as usize));
        }
    };
    if len == 6 && fs.read(p.as_ref()).ok()?.as_slice() == b"hidden" {
        return Some(crate::gfx::Image { w: 0, h: 0, px: Vec::new() });
    }
    if len != LEN as u64 { return None; }
    let bytes = fs.read(p.as_ref()).ok()?;
    if bytes.len() != LEN || !bytes.chunks_exact(4).any(|p| p[3] != 0) { return None; }
    let px = bytes.chunks_exact(4).map(|p| u32::from_be_bytes([p[3],p[0],p[1],p[2]])).collect();
    let img = crate::gfx::Image { w: 512, h: 512, px };
    let side = ((512.0 * scale) as usize).clamp(1, 768);
    Some(if side == 512 { img } else { img.scaled(side, side) })
}
