//! Pack discovery and thumbnail decoding stay off the UI thread.
use super::*;
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::{self, TryRecvError};

type Entry = (String, PathBuf);
pub(super) type Preview = (usize, Option<RgbaImage>);
pub(super) type Stamp = Vec<(OsString, u64, u64, u64, i64, i64)>;

fn stamp(dir: &Path) -> Option<Stamp> {
    if dir == Path::new("@kitten") {
        return Some(Vec::new());
    }
    let mut files = vec![dir.join("conf.yml")];
    for (i, entry) in fs::read_dir(dir.join("assets")).ok()?.enumerate() {
        // Unusually large directories can still load, but do not cache them.
        if i >= 256 {
            return None;
        }
        let path = entry.ok()?.path();
        if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("png" | "jpg" | "jpeg")
        ) {
            files.push(path);
        }
    }
    files.sort_unstable();
    files
        .into_iter()
        .map(|path| {
            let m = path.metadata().ok()?;
            Some((
                path.file_name()?.to_owned(),
                m.dev(),
                m.ino(),
                m.len(),
                m.ctime(),
                m.ctime_nsec(),
            ))
        })
        .collect()
}

pub(super) struct Catalog {
    list: Vec<Entry>,
    stamps: Vec<Option<Stamp>>,
    shipped: bool,
    settings: Option<serde_json::Value>,
}

fn discover(chosen: Option<PathBuf>) -> io::Result<Catalog> {
    if let Some(dir) = chosen {
        choose(dir)?;
    }
    let root = directory();
    let installed = release::path();
    let shipped = installed.is_dir();
    let mut list = vec![("FurrOS · Mint".into(), "@kitten".into())];
    list.extend(packs(&root));
    if root != installed && shipped {
        let extra = packs(&installed);
        list.extend(
            extra
                .iter()
                .filter(|(_, path)| {
                    !path
                        .file_name()
                        .and_then(|v| v.to_str())
                        .and_then(|s| s.strip_suffix("-grid"))
                        .is_some_and(|stem| extra.iter().any(|(_, p)| p.ends_with(stem)))
                })
                .cloned(),
        );
    }
    let stamps = list.iter().map(|(_, p)| stamp(p)).collect();
    let settings = fs::read(file().with_file_name("companion.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Ok(Catalog {
        list,
        stamps,
        shipped,
        settings,
    })
}

impl Panel {
    pub(super) fn reload(&mut self) {
        self.scan_packs(None);
    }

    pub(super) fn scan_packs(&mut self, chosen: Option<PathBuf>) {
        if self.scan.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.scan = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(discover(chosen));
        });
    }

    fn set_catalog(&mut self, catalog: Catalog) {
        // Only a matching path and complete file identity may reuse a texture.
        // Retry broken packs and abandon the previous receiver on every reload.
        self.decoding = None;
        let mut old: HashMap<_, _> = self
            .list
            .drain(..)
            .zip(self.stamps.drain(..))
            .zip(self.thumbs.drain(..))
            .filter_map(|(((_, path), stamp), texture)| Some((path, (stamp?, texture?))))
            .collect();
        self.list = catalog.list;
        self.stamps = catalog.stamps;
        self.shipped = catalog.shipped;
        self.selected = 0;
        if let Some(settings) = catalog.settings {
            self.selected = self
                .list
                .iter()
                .position(|(_, dir)| {
                    settings["pack"]
                        .as_str()
                        .is_some_and(|p| same_pack(Path::new(p), dir))
                })
                .unwrap_or_default();
            self.prefs = Preferences::read(&settings);
            if let Some(size) = settings["size"].as_u64() {
                self.size = size.clamp(48, 240) as u32;
            }
            if let Some(speed) = settings["speed"].as_u64() {
                self.speed = speed.clamp(10, 400) as u32;
            }
        }
        self.applied = Some((self.selected, self.size, self.speed, self.prefs));
        let mut queue = Vec::new();
        self.waiting.clear();
        for (i, (_, path)) in self.list.iter().enumerate() {
            let cached = old
                .remove(path)
                .filter(|(stamp, _)| Some(stamp) == self.stamps[i].as_ref())
                .map(|(_, texture)| texture);
            if cached.is_none() {
                queue.push((i, path.clone()));
            }
            self.waiting.push(cached.is_none());
            self.thumbs.push(cached);
        }
        if queue.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(2);
        self.decoding = Some(rx);
        std::thread::spawn(move || {
            for (idx, dir) in queue {
                let mut clips = [(0, 0); 9];
                let frame = load_frames(&dir, 128, &mut clips)
                    .ok()
                    .and_then(|mut frames| frames.get_mut(clips[2].0).map(std::mem::take));
                if tx.send((idx, frame)).is_err() {
                    break;
                }
            }
        });
    }

    pub(super) fn catalog_ready(&mut self, ctx: &egui::Context) -> bool {
        if let Some(rx) = &self.scan {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(32));
                    return false;
                }
            };
            self.scan = None;
            match result {
                Ok(catalog) => self.set_catalog(catalog),
                Err(e) => self.message = e.to_string(),
            }
        }
        if let Some(rx) = &self.decoding {
            // Upload at most one texture per frame, even when the queue is full.
            match rx.try_recv() {
                Ok((idx, frame)) => {
                    self.thumbs[idx] = frame.map(|image| {
                        ctx.load_texture(
                            self.list[idx].1.to_string_lossy(),
                            egui::ColorImage::from_rgba_unmultiplied([128, 128], image.as_raw()),
                            egui::TextureOptions::NEAREST,
                        )
                    });
                    self.waiting[idx] = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.decoding = None;
                    self.waiting.fill(false);
                }
                Err(TryRecvError::Empty) => {}
            }
            ctx.request_repaint_after(Duration::from_millis(32));
        }
        !self.list.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn catalog() -> Catalog {
        Catalog {
            list: vec![("Mint".into(), "@kitten".into())],
            stamps: vec![Some(vec![])],
            shipped: false,
            settings: None,
        }
    }

    #[test]
    fn refresh_reuses_only_complete_previews() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "Mint",
            egui::ColorImage::new([1, 1], egui::Color32::WHITE),
            egui::TextureOptions::NEAREST,
        );
        let id = texture.id();
        let mut panel = Panel {
            list: catalog().list,
            stamps: catalog().stamps,
            thumbs: vec![Some(texture)],
            ..Panel::default()
        };
        panel.set_catalog(catalog());
        assert_eq!(panel.thumbs[0].as_ref().unwrap().id(), id);
        assert!(panel.decoding.is_none());
        assert!(!panel.waiting[0]);
        panel.thumbs[0] = None;
        panel.set_catalog(catalog());
        assert!(panel.waiting[0]);
        assert!(panel.decoding.is_some());
    }

    #[test]
    fn refresh_drops_stale_receiver_and_preserves_selection() {
        let (old, rx) = mpsc::sync_channel(2);
        let mut panel = Panel {
            decoding: Some(rx),
            ..Panel::default()
        };
        let mut next = catalog();
        next.list.push(("Two".into(), "@test".into()));
        next.stamps.push(None);
        next.settings = Some(serde_json::json!({"pack":"@test","size":300,"speed":7}));
        panel.set_catalog(next);
        assert!(old.send((0, None)).is_err());
        assert_eq!(panel.selected, 1);
        assert_eq!((panel.size, panel.speed), (240, 10));
        assert_eq!(panel.waiting, vec![true, true]);
    }

    #[test]
    fn scan_never_waits_for_a_slow_directory() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut panel = Panel {
            scan: Some(rx),
            ..Panel::default()
        };
        let ctx = egui::Context::default();
        assert!(!panel.catalog_ready(&ctx));
        assert!(panel.list.is_empty());
        panel.reload();
        tx.send(Ok(catalog())).unwrap();
        assert!(panel.catalog_ready(&ctx));
        assert_eq!(panel.list.len(), 1);
    }
}
