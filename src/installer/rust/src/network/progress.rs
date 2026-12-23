//! Observe an existing pacman transaction without treating progress as verification.
use super::{same_archives, Result, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(super) struct Transfer<'a> {
    pending: BTreeMap<&'a str, u64>,
    pub packages: usize,
    pub bytes: u64,
}

impl<'a> Transfer<'a> {
    pub fn from_plan(files: &Value, plan: &'a Value) -> Result<Self> {
        same_archives(files, plan)?;
        let rows = plan.as_object().ok_or("missing availability manifest")?;
        let mut pending = BTreeMap::new();
        let mut bytes = 0u64;
        for (name, entry) in rows {
            // pacman -Sp reports zero for an archive already available in its cache.
            let size = entry[1].as_u64().ok_or("invalid package download size")?;
            if size > 0 {
                bytes = bytes
                    .checked_add(size)
                    .ok_or("package download size overflow")?;
                pending.insert(name.as_str(), size);
            }
        }
        Ok(Self {
            pending,
            packages: rows.len(),
            bytes,
        })
    }

    pub fn sample(&self, cache: &Path) -> (usize, u64) {
        let mut found = BTreeMap::new();
        self.scan(cache, true, &mut found);
        let ready =
            self.packages - self.pending.len() + found.values().filter(|(_, done)| *done).count();
        (ready, found.values().map(|(bytes, _)| bytes).sum())
    }

    fn scan(&self, dir: &Path, root: bool, found: &mut BTreeMap<&'a str, (u64, bool)>) {
        // Files can disappear between read_dir and metadata during pacman's final rename.
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let filename = entry.file_name();
            let Some(name) = filename.to_str() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // libalpm 7 isolates concurrent downloads in download-XXXXXX. Older
            // pacman writes directly in the cache. Never descend through links.
            if root
                && kind.is_dir()
                && name.strip_prefix("download-").is_some_and(|suffix| {
                    suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
                })
            {
                self.scan(&entry.path(), false, found);
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let archive = name.strip_suffix(".part").unwrap_or(name);
            let Some((&key, &expected)) = self.pending.get_key_value(archive) else {
                continue;
            };
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || meta.len() > expected {
                continue;
            }
            // Count a file only once if a retry or the final rename exposes two paths.
            let progress = found.entry(key).or_default();
            progress.0 = progress.0.max(meta.len());
            progress.1 |= name == archive && meta.len() == expected;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bootstrap::Scratch, json};
    // Do not require the Linux-only private workspace helper in filesystem tests.
    fn temp_cache() -> Scratch {
        let path = std::env::temp_dir().join(format!(
            "furros-cache-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Scratch(path)
    }

    const BIG: &str = "browser-1-1-x86_64.pkg.tar.zst";
    const SMALL: &str = "icons-1-1-any.pkg.tar.zst";

    #[test]
    fn tracks_staged_partial_and_completed_archives_once() {
        let temp = temp_cache();
        let cache = &temp.0;
        let staged = cache.join("download-1aAbB0");
        fs::create_dir(&staged).unwrap();
        let files = json!({(BIG):"a",(SMALL):"b"});
        let plan = json!({(BIG):["extra",8],(SMALL):["extra",2]});
        let transfer = Transfer::from_plan(&files, &plan).unwrap();
        assert_eq!((transfer.packages, transfer.bytes), (2, 10));
        assert_eq!(transfer.sample(cache), (0, 0));
        fs::write(staged.join(format!("{BIG}.part")), b"1234").unwrap();
        fs::write(staged.join(SMALL), b"ok").unwrap();
        fs::write(staged.join(format!("{BIG}.sig")), b"sig").unwrap();
        fs::write(cache.join("other.pkg.tar.zst"), b"extra").unwrap();
        assert_eq!(transfer.sample(cache), (1, 6));
        fs::write(cache.join(format!("{BIG}.part")), b"123").unwrap();
        assert_eq!(transfer.sample(cache), (1, 6));
        fs::write(cache.join(BIG), b"12345678").unwrap();
        fs::rename(staged.join(SMALL), cache.join(SMALL)).unwrap();
        assert_eq!(transfer.sample(cache), (2, 10));
    }

    #[test]
    fn cached_packages_and_invalid_sizes() {
        let files = json!({(BIG):"a",(SMALL):"b"});
        let plan = json!({(BIG):["extra",0],(SMALL):["extra",0]});
        let transfer = Transfer::from_plan(&files, &plan).unwrap();
        let temp = temp_cache();
        assert_eq!(transfer.sample(&temp.0), (2, 0));
        for invalid in [
            json!({(BIG):["extra",3]}),
            json!({(BIG):["extra",u64::MAX],(SMALL):["extra",1]}),
            json!({(BIG):["extra",-1],(SMALL):["extra",1]}),
        ] {
            assert!(Transfer::from_plan(&files, &invalid).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn ignores_links_unrelated_folders_and_oversize_partials() {
        use std::os::unix::fs::symlink;
        let temp = temp_cache();
        let cache = &temp.0;
        let other = cache.join("download-elsewhere");
        fs::create_dir(&other).unwrap();
        fs::write(other.join(BIG), b"ok").unwrap();
        symlink(&other, cache.join("download-ABC123")).unwrap();
        symlink(other.join(BIG), cache.join(BIG)).unwrap();
        fs::write(cache.join(format!("{BIG}.part")), b"oversize").unwrap();
        let plan = json!({(BIG):["core",2]});
        let transfer = Transfer::from_plan(&json!({(BIG):"a"}), &plan).unwrap();
        assert_eq!(transfer.sample(cache), (0, 0));
    }
}
