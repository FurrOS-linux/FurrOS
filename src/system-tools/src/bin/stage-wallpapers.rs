//! Build-only staging. Arch ships still frames and fetches videos on demand.
//! Ubuntu can also embed clips supplied by the builder.
use furros_system_tools::wallpaper_manifest::{valid, video_entry, video_metadata};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fmt::Write as _,
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const USAGE: &str = "stage-wallpapers arch SOURCE MANIFEST [HTTPS_MIRROR ...]\nstage-wallpapers ubuntu SOURCE MANIFEST";
const CATALOG: &str = include_str!("../../../installer/ui/resources/catalog.json");
// Existing collections can contain temporarily withdrawn entries.
const HIDDEN: &[&str] = &[
    "anim-bloodpop",
    "anim-bothered",
    "anim-just-be-competent",
    "anim-p3t",
    "anim-pitbull-terrier",
    "anim-plug-me-in",
    "anim-two",
];

#[derive(Deserialize)]
struct Catalog {
    animated: Vec<(String, String, bool)>,
}

struct Pending {
    target: PathBuf,
    file: NamedTempFile,
}

impl Pending {
    fn new(target: &Path) -> Result<Self> {
        if target.is_dir() {
            return Err(format!("Expected file at {}", target.display()).into());
        }
        let parent = target.parent().ok_or("Missing destination directory")?;
        Ok(Self {
            target: target.to_owned(),
            file: NamedTempFile::new_in(parent)?,
        })
    }

    fn copy(source: &Path, target: &Path, embed: bool) -> Result<Self> {
        let mut pending = Self::new(target)?;
        let mut input = File::open(source)?;
        let meta = input.metadata()?;
        let size = io::copy(&mut input, pending.file.as_file_mut())?;
        if size == 0 || size != meta.len() {
            return Err(format!("Empty or incomplete wallpaper: {}", source.display()).into());
        }
        let mode = if embed {
            meta.permissions().mode() & 0o777
        } else {
            0o644
        };
        pending
            .file
            .as_file()
            .set_permissions(fs::Permissions::from_mode(mode))?;
        Ok(pending)
    }
}

// Arch compares the bytes in the signed wallpaper package with the Live copy.
// Preserve the sorted, two-space, ASCII JSON and final newline of existing builds.
fn encode(manifest: &Value) -> Result<Vec<u8>> {
    let source = serde_json::to_string_pretty(manifest)?;
    let mut output = String::with_capacity(source.len() + 1);
    for c in source.chars() {
        if c < '\u{7f}' {
            output.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                write!(output, "\\u{unit:04x}")?;
            }
        }
    }
    output.push('\n');
    Ok(output.into_bytes())
}

fn stage(source: &Path, target: &Path, mirrors: Option<&[String]>) -> Result<()> {
    let embed = mirrors.is_none();
    let dir = target.parent().ok_or("Missing manifest directory")?;
    if source.canonicalize()? == dir.canonicalize()? {
        return Err("Source and destination must be different directories".into());
    }
    let catalog: Catalog = serde_json::from_str(CATALOG)?;
    let mut assets = BTreeMap::new();
    for item in fs::read_dir(source)? {
        let path = item?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("anim-")
            || !matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("png" | "mp4")
            )
        {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if HIDDEN.contains(&stem) {
            continue;
        }
        if !catalog.animated.iter().any(|(s, _, _)| s == stem) {
            if embed {
                continue;
            }
            return Err(format!("Wallpaper outside the approved catalog: {name}").into());
        }
        if !path.is_file() {
            return Err(format!("Expected a regular wallpaper file: {name}").into());
        }
        assets.insert(name.to_owned(), path);
    }

    let mut manifest: Value = match fs::read(target) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if !embed && e.kind() == io::ErrorKind::NotFound => {
            json!({"videos":{}, "mirrors":[]})
        }
        Err(e) => return Err(e.into()),
    };
    if !valid(&manifest) {
        return Err("Existing video manifest is invalid".into());
    }
    let mut pending = Vec::new();
    let mut has_video = false;
    for (name, path) in &assets {
        let video = name.ends_with(".mp4");
        if !video || embed {
            pending.push(Pending::copy(path, &dir.join(name), embed)?);
        }
        if video {
            if !embed {
                let frame = path.with_extension("png");
                if !frame.is_file() || frame.metadata()?.len() == 0 {
                    return Err(format!("Missing still frame for {name}").into());
                }
            }
            // In the Ubuntu image, hash the exact staged bytes.
            let input = if embed {
                pending.last().unwrap().file.path()
            } else {
                path
            };
            let metadata = video_metadata(input)?;
            if !video_entry(name, &metadata)
                || metadata["size"].as_u64() != Some(path.metadata()?.len())
            {
                return Err(format!("Invalid or incomplete wallpaper video: {name}").into());
            }
            manifest["videos"][name] = metadata;
            has_video = true;
        }
    }
    if embed || has_video {
        if let Some(urls) = mirrors {
            manifest = json!({"videos":manifest["videos"],"mirrors":urls});
        }
        if !valid(&manifest) {
            return Err("Invalid video wallpaper manifest or mirror URLs".into());
        }
        let mut entry = Pending::new(target)?;
        entry.file.write_all(&encode(&manifest)?)?;
        entry
            .file
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
        pending.push(entry);
    }
    // Validate the entire input before publishing any file. Manifest goes last.
    for entry in pending {
        entry.file.persist(entry.target)?;
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [help] if matches!(help.as_str(), "-h" | "--help") => {
            println!("{USAGE}");
            Ok(())
        }
        [kind, source, target, mirrors @ ..] if kind == "arch" => {
            stage(Path::new(source), Path::new(target), Some(mirrors))
        }
        [kind, source, target] if kind == "ubuntu" => {
            stage(Path::new(source), Path::new(target), None)
        }
        _ => Err(USAGE.into()),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("stage-wallpapers: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use furros_system_tools::wallpaper_manifest::load_manifest;
    const BASE: &str = "https://example.org/frames";
    const FRAME: &str = "anim-number.png";
    const VIDEO: &str = "anim-number.mp4";
    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("my videos");
        let target = root.path().join("animated/video-manifest.json");
        fs::create_dir(&source).unwrap();
        fs::create_dir(target.parent().unwrap()).unwrap();
        fs::write(
            &target,
            encode(&json!({"mirrors":[BASE],"videos":{
                "anim-kismet.mp4":{"size":1,"sha256":"a".repeat(64)}
            }}))
            .unwrap(),
        )
        .unwrap();
        (root, source, target)
    }
    #[test]
    fn arch_publishes_only_frames_and_preserves_old_metadata() {
        let (_root, src, target) = setup();
        let dir = target.parent().unwrap();
        fs::write(src.join(FRAME), b"frame").unwrap();
        fs::write(src.join(VIDEO), b"abc").unwrap();
        fs::write(src.join("ignored.txt"), b"ignored").unwrap();
        for stem in HIDDEN {
            fs::write(src.join(format!("{stem}.mp4")), b"hidden").unwrap();
        }
        let mirrors = ["https://mirror.example/latest".to_owned(), BASE.to_owned()];
        stage(&src, &target, Some(&mirrors)).unwrap();
        let data = load_manifest(&target);
        assert_eq!(data["videos"][VIDEO]["size"], 3);
        assert_eq!(
            data["videos"][VIDEO]["sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(data["videos"].as_object().unwrap().len(), 2);
        assert_eq!(data["videos"]["anim-kismet.mp4"]["size"], 1);
        assert_eq!(data["mirrors"], json!(mirrors));
        assert_eq!(fs::read(dir.join(FRAME)).unwrap(), b"frame");
        assert_eq!(
            dir.join(FRAME).metadata().unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(!dir.join(VIDEO).exists());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        let saved = fs::read(&target).unwrap();
        stage(&src, &target, Some(&mirrors)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), saved);
    }
    #[test]
    fn frames_without_videos_do_not_replace_the_arch_manifest() {
        let (_root, src, target) = setup();
        let before = fs::read(&target).unwrap();
        fs::write(src.join(FRAME), b"standalone").unwrap();
        stage(&src, &target, Some(&["https://example.com/new".into()])).unwrap();
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(
            fs::read(target.with_file_name(FRAME)).unwrap(),
            b"standalone"
        );
    }
    #[test]
    fn rejected_assets_leave_previously_staged_files_untouched() {
        let (_root, src, target) = setup();
        let before = fs::read(&target).unwrap();
        let frame = target.with_file_name(FRAME);
        fs::write(&frame, b"old").unwrap();
        fs::write(src.join(VIDEO), b"new").unwrap();
        assert!(stage(&src, &target, Some(&[])).is_err());
        fs::write(src.join(FRAME), b"").unwrap();
        assert!(stage(&src, &target, Some(&[])).is_err());
        fs::write(src.join(FRAME), b"new").unwrap();
        assert!(stage(&src, &target, Some(&["http://example.org".into()])).is_err());
        fs::write(src.join(VIDEO), b"").unwrap();
        assert!(stage(&src, &target, Some(&[])).is_err());
        fs::write(src.join(VIDEO), b"valid").unwrap();
        fs::write(src.join("anim-new.mp4"), b"unknown").unwrap();
        assert!(stage(&src, &target, Some(&[])).is_err());
        assert_eq!(fs::read(&frame).unwrap(), b"old");
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 2);
    }
    #[test]
    fn ubuntu_embeds_approved_files_and_keeps_mirror_order() {
        let (_root, src, target) = setup();
        fs::write(src.join("anim-test.mp4"), b"unknown").unwrap();
        fs::write(src.join(VIDEO), b"approved").unwrap();
        stage(&src, &target, None).unwrap();
        assert_eq!(fs::read(target.with_file_name(VIDEO)).unwrap(), b"approved");
        assert!(!target.with_file_name("anim-test.mp4").exists());
        let data = load_manifest(&target);
        assert_eq!(data["mirrors"], json!([BASE]));
        assert_eq!(data["videos"][VIDEO]["size"], 8);
        assert!(data["videos"].get("anim-test.mp4").is_none());
    }
    #[test]
    fn ascii_serialization_including_non_bmp_characters_matches_the_archive() {
        let data = json!({"z":"ü🧩\u{7f}","a":[]});
        let file = encode(&data).unwrap();
        assert_eq!(
            file,
            b"{\n  \"a\": [],\n  \"z\": \"\\u00fc\\ud83e\\udde9\\u007f\"\n}\n"
        );
        assert_eq!(serde_json::from_slice::<Value>(&file).unwrap(), data);
    }
}
