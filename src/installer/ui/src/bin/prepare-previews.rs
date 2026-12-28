//! Build-time only. Keep full-size stills for the desktop and small copies for gallery tiles.
#[path = "../preview.rs"]
mod preview;

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::Path;

fn prepare(source: &Path, target: &Path) -> io::Result<()> {
    for path in [source, target] {
        if path.is_symlink() {
            return Err(io::Error::other(format!(
                "Unexpected symlink {}",
                path.display()
            )));
        }
    }
    let file = match File::open(source) {
        Ok(file) => file,
        // A catalog entry may ship only a preview. Leave that fallback intact.
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let frame = preview::decode(BufReader::new(file), 360, 203)
        .map_err(|e| io::Error::other(format!("Invalid still {}: {e}", source.display())))?;
    frame.into_rgb8().save(target).map_err(io::Error::other)
}

fn main() -> io::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::other("Missing airootfs"))?;
    let share = Path::new(&root).join("usr/share");
    let stills = share.join("backgrounds/furros/animated");
    let thumbs = share.join("furros/thumbs");
    let data: serde_json::Value =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/personal.json")))?;
    let entries = data["animated"]
        .as_array()
        .ok_or_else(|| io::Error::other("Missing animation list"))?;
    fs::create_dir_all(&thumbs)?;
    for item in entries {
        let stem = item[0]
            .as_str()
            .filter(|s| {
                s.starts_with("anim-")
                    && s.bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
            .ok_or_else(|| io::Error::other("Invalid animation name"))?;
        let filename = format!("{stem}.png");
        prepare(&stills.join(&filename), &thumbs.join(&filename))?;
    }
    Ok(())
}

#[test]
fn generate_preview_without_changing_original_or_losing_fallback() -> io::Result<()> {
    use image::{GenericImageView, RgbImage};
    let root = std::env::temp_dir().join(format!("preview-test-{}", std::process::id()));
    fs::create_dir(&root)?;
    let src = root.join("original.png");
    let dst = root.join("preview.png");
    fs::write(&dst, b"existing preview")?;
    prepare(&src, &dst)?;
    assert_eq!(fs::read(&dst)?, b"existing preview");
    fs::write(&src, b"invalid")?;
    assert!(prepare(&src, &dst).is_err());
    assert_eq!(fs::read(&dst)?, b"existing preview");
    RgbImage::new(1920, 1080).save(&src).unwrap();
    let original = fs::read(&src)?;
    prepare(&src, &dst)?;
    assert_eq!(fs::read(&src)?, original);
    let preview = image::open(&dst).unwrap();
    assert_eq!(preview.dimensions(), (360, 203));
    fs::remove_file(src)?;
    fs::remove_file(dst)?;
    fs::remove_dir(root)
}
