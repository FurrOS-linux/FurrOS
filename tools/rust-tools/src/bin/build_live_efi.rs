//! Build an EFI template inside an isolated staging directory with grub-mkimage.
use anyhow::{bail, Context, Result};
use furros_build_tools::digest;
use std::{env, fs, path::Path, process::Command};
const CONFIG: &str = r#"set fid=11111111-2222-3333-4444-555555555555
search --no-floppy --file --set=win /FurrOS/live.iso
loopback live ($win)/FurrOS/live.iso
linux (live)/arch/boot/x86_64/vmlinuz-linux archisobasedir=arch img_dev=/dev/disk/by-partuuid/$fid img_loop=FurrOS/live.iso copytoram=y furros_keep_windows=$fid
initrd (live)/arch/boot/x86_64/initramfs-linux.img
boot
echo "FurrOS Live failed. Select Windows Boot Manager."
sleep 6
exit
"#;
const UBUNTU: &str = r#"set fid=11111111-2222-3333-4444-555555555555
search --no-floppy --file --set=win /FurrOS/live.iso
loopback live ($win)/FurrOS/live.iso
linux (live)/casper/vmlinuz boot=casper furros_ram=$fid quiet splash ---
initrd (live)/casper/initrd
boot
echo "FurrOS Live failed. Select Windows Boot Manager."
sleep 6
exit
"#;
const MODULES:&str="part_gpt ntfs ntfscomp fat iso9660 search search_fs_file loopback linux normal boot echo sleep test";
const EXPECTED: &str = "d9ff7b709a21629022195f8d79ad01dcfc1317bf7f524d4c2c499d65b9b38662";
const MARKER: &[u8] = b"11111111-2222-3333-4444-555555555555";
fn config(edition: &str) -> Result<Vec<u8>> {
    let s = match edition {
        "r4" | "arch" => CONFIG,
        "ubuntu" => UBUNTU,
        _ => bail!("Unknown edition {edition}"),
    };
    let mut bytes = s.as_bytes().to_vec();
    if bytes.len() < 475 {
        bytes.resize(475, b' ')
    }
    Ok(bytes)
}
fn valid_template(data: &[u8]) -> bool {
    data.starts_with(b"MZ") && data.windows(MARKER.len()).filter(|x| *x == MARKER).count() == 1
}
fn build(out: &Path, edition: &str) -> Result<()> {
    let work = tempfile::tempdir()?;
    let cfg = work.path().join("boot.cfg");
    let live = work.path().join("live.efi");
    fs::write(&cfg, config(edition)?)?;
    let st = Command::new("grub-mkimage")
        .args([
            "-O",
            "x86_64-efi",
            "-C",
            "none",
            "-p",
            "/EFI/FurrOS-Live",
            "-c",
        ])
        .arg(cfg)
        .arg("-o")
        .arg(&live)
        .args(MODULES.split_whitespace())
        .status()?;
    if !st.success() {
        bail!("grub-mkimage failed")
    };
    if edition == "r4" && digest(&live)? != EXPECTED {
        bail!("Unexpected GRUB build. Use the GRUB package from R4.")
    };
    let data = fs::read(live)?;
    if !valid_template(&data) {
        bail!("Invalid GRUB template")
    };
    fs::write(out, data)?;
    Ok(())
}
fn main() -> Result<()> {
    let mut a = env::args().skip(1);
    let out = a.next().context("output template path required")?;
    let edition = a.next().unwrap_or("r4".into());
    if a.next().is_some() {
        bail!("unexpected argument")
    };
    build(Path::new(&out), &edition)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_and_template() {
        assert_eq!(config("arch").unwrap().len(), 475);
        assert!(config("ubuntu").unwrap().starts_with(b"set fid="));
        assert!(config("unknown").is_err());
        let data = [b"MZ".as_slice(), MARKER].concat();
        assert!(valid_template(&data));
        assert!(!valid_template(&[data.as_slice(), MARKER].concat()));
        assert!(!valid_template(MARKER));
    }
}
