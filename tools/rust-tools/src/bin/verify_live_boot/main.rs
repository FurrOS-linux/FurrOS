//! Verify actual Arch live boot files in ISO9660 and the appended EFI partition.
//! Read-only by default. No loop devices, mounting, or running software from the ISO.
mod headers;
mod menus;
mod order;

use anyhow::{bail, ensure, Context, Result};
use furros_build_tools::iso::{live_root, squashfs, xorriso};
use furros_build_tools::{command_text, digest, regular};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};
use tempfile::tempdir;

fn read(root: &Path, path: &str) -> Result<String> {
    let file = root.join(path);
    regular(&file)?;
    ensure!(
        file.metadata()?.len() < 64 * 1024,
        "Unexpected size of {path}"
    );
    Ok(fs::read_to_string(file)?)
}
fn compare(iso: &Path, layout: &headers::Layout, root: &Path, path: &str) -> Result<()> {
    let file = root.join(path);
    regular(&file)?;
    let temp = root.join("esp-member");
    let mut disk = iso.as_os_str().to_os_string();
    disk.push(format!("@@{}", layout.efi_offset));
    command_text(
        Command::new("mcopy")
            .args(["-i"])
            .arg(disk)
            .arg(format!("::/{path}"))
            .arg(&temp),
    )
    .with_context(|| format!("Reading {path} from the EFI partition"))?;
    ensure!(
        file.metadata()?.len() == temp.metadata()?.len() && digest(&file)? == digest(&temp)?,
        "USB partition and ISO9660 copies of {path} differ"
    );
    fs::remove_file(temp)?;
    Ok(())
}
// An ISO can have a working boot menu and a loadable initramfs but no
// matching drivers after switching to the Live root.
fn check_modules(dir: &Path, kernel: &Path, release: &str, name: &str) -> Result<()> {
    let path = dir.join("usr/lib/modules").join(release);
    ensure!(
        read(&path, "pkgbase")?.trim() == name,
        "Incorrect kernel package for {release}"
    );
    let copy = path.join("vmlinuz");
    regular(&copy)?;
    ensure!(
        digest(&copy)? == digest(kernel)?,
        "Live kernel differs from the boot kernel for {release}"
    );
    for file in ["modules.alias", "modules.dep", "modules.builtin"] {
        let p = path.join(file);
        regular(&p)?;
        ensure!(p.metadata()?.len() != 0, "Empty {file} for {release}");
    }
    Ok(())
}

fn inspect_modules(iso: &Path, root: &Path, versions: &[(&str, String)]) -> Result<()> {
    let live = live_root(iso, root)?;
    let dir = root.join("modules");
    let mut cmd = squashfs();
    cmd.arg("-offset")
        .arg(live.offset.to_string())
        .args(["-no-xattrs", "-d"])
        .arg(&dir)
        .arg(live.file);
    for (_, release) in versions {
        for file in [
            "pkgbase",
            "vmlinuz",
            "modules.alias",
            "modules.dep",
            "modules.builtin",
        ] {
            cmd.arg(format!("usr/lib/modules/{release}/{file}"));
        }
    }
    command_text(&mut cmd)?;
    for (name, version) in versions {
        let kernel = root.join(format!("arch/boot/x86_64/vmlinuz-{name}"));
        check_modules(&dir, &kernel, version, name)
            .with_context(|| format!("Checking the {version} Live module tree"))?;
        if *name == "linux" {
            let aliases = fs::read(
                dir.join("usr/lib/modules")
                    .join(version)
                    .join("modules.alias"),
            )?;
            let file = fs::File::open(root.join("boot/syslinux/hdt/modalias.gz"))?;
            let mut hdt = Vec::new();
            flate2::read::MultiGzDecoder::new(file)
                .take(aliases.len() as u64 + 1)
                .read_to_end(&mut hdt)?;
            ensure!(
                hdt == aliases,
                "BIOS HDT module aliases differ from the default Live kernel {version}"
            );
        }
        println!("{version}: matching kernel and Live module indexes");
    }
    Ok(())
}

fn inspect(iso: &Path, version: &str, normalize: bool) -> Result<()> {
    regular(iso)?;
    let iso = iso.canonicalize()?;
    let iso = iso.as_path();
    let report = command_text(xorriso(iso).args([
        "-report_el_torito",
        "plain",
        "-report_system_area",
        "plain",
        "-pvd_info",
        "-end",
    ]))?;
    let layout = headers::layout(&report, iso.metadata()?.len())?;
    if normalize {
        order::normalize(iso, &layout)?;
    }
    let tmp = tempdir()?;
    let root = tmp.path();
    let mut files = vec![
        "arch/version".to_owned(),
        "boot/syslinux/archiso_sys.cfg".into(),
        "boot/syslinux/archiso_sys-linux.cfg".into(),
        "boot/syslinux/hdt/modalias.gz".into(),
    ];
    let shared_start = files.len();
    files.push("loader/loader.conf".into());
    let efi = [
        ("EFI/BOOT/BOOTIA32.EFI", 0x014c),
        ("EFI/BOOT/BOOTx64.EFI", 0x8664),
    ];
    files.extend(efi.iter().map(|(p, _)| p.to_string()));
    files.extend(
        menus::ENTRIES
            .iter()
            .map(|(_, f)| format!("loader/entries/{f}")),
    );
    for kernel in ["linux", "linux-lts"] {
        files.push(format!("arch/boot/x86_64/vmlinuz-{kernel}"));
        files.push(format!("arch/boot/x86_64/initramfs-{kernel}.img"));
    }
    let mut cmd = xorriso(iso);
    for f in &files {
        let full = root.join(f);
        fs::create_dir_all(full.parent().unwrap())?;
        cmd.arg("-extract").arg(format!("/{f}")).arg(full);
    }
    command_text(cmd.arg("-end"))?;
    ensure!(
        read(root, "arch/version")?.trim() == version,
        "Different /arch/version"
    );
    for file in &files[shared_start..] {
        compare(iso, &layout, root, file)?;
    }
    for (name, machine) in efi {
        let path = root.join(name);
        ensure!(
            path.metadata()?.len() < 16 * 1024 * 1024,
            "Unexpected EFI size"
        );
        headers::efi(&fs::read(path)?, machine).with_context(|| name)?;
    }
    menus::defaults(
        &read(root, "boot/syslinux/archiso_sys.cfg")?,
        &read(root, "loader/loader.conf")?,
    )?;
    let bios = read(root, "boot/syslinux/archiso_sys-linux.cfg")?;
    for &(id, file) in menus::ENTRIES {
        if !menus::ia32(id) {
            menus::check(&menus::bios(&bios, id)?, id, true, &layout.uuid)
                .with_context(|| format!("BIOS {id}"))?;
        }
        let text = read(root, &format!("loader/entries/{file}"))?;
        menus::check(&text, id, false, &layout.uuid).with_context(|| format!("UEFI {file}"))?;
    }
    println!(
        "{} BIOS and {} UEFI entries, medium {}",
        menus::ENTRIES
            .iter()
            .filter(|(id, _)| !menus::ia32(id))
            .count(),
        menus::ENTRIES.len(),
        layout.uuid
    );
    let mut versions = Vec::new();
    for name in ["linux", "linux-lts"] {
        let vmlinuz = root.join(format!("arch/boot/x86_64/vmlinuz-{name}"));
        let initrd = root.join(format!("arch/boot/x86_64/initramfs-{name}.img"));
        let mut header = Vec::new();
        fs::File::open(vmlinuz)?
            .take(128 * 1024)
            .read_to_end(&mut header)?;
        let version = headers::kernel(&header)?;
        ensure!(
            version.ends_with("-lts") == (name == "linux-lts"),
            "Wrong {name} kernel family: {version}"
        );
        let files = command_text(
            Command::new("lsinitcpio")
                .env("LC_ALL", "C")
                .arg("-l")
                .arg(&initrd),
        )?;
        headers::initramfs(&files, version)?;
        let early = command_text(
            Command::new("lsinitcpio")
                .env("LC_ALL", "C")
                .args(["--early", "-l"])
                .arg(&initrd),
        )?;
        headers::microcode(&early)?;
        println!("{name}: kernel {version}, matching initramfs and Archiso hooks");
        versions.push((name, version.to_owned()));
    }
    inspect_modules(iso, root, &versions)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "Usage: verify_live_boot [--order-efi] IMAGE.iso VERSION";
    match args.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => println!("{usage}"),
        [iso, version] => inspect(
            &PathBuf::from(iso),
            version.to_str().context("Expected release version")?,
            false,
        )?,
        [flag, iso, version] if flag == "--order-efi" => inspect(
            &PathBuf::from(iso),
            version.to_str().context("Expected release version")?,
            true,
        )?,
        _ => bail!("{usage}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_mixed_and_empty_kernel_files_are_rejected() {
        let dir = tempdir().unwrap();
        let base = dir.path().join("usr/lib/modules/6.1-lts");
        fs::create_dir_all(&base).unwrap();
        let kernel = dir.path().join("linux-lts");
        fs::write(&kernel, "test kernel").unwrap();
        for file in ["modules.alias", "modules.dep", "modules.builtin"] {
            fs::write(base.join(file), "entry").unwrap();
        }
        let check = || check_modules(dir.path(), &kernel, "6.1-lts", "linux-lts");
        assert!(check().is_err());
        fs::write(base.join("pkgbase"), "linux-lts\n").unwrap();
        fs::write(base.join("vmlinuz"), "old kernel").unwrap();
        assert!(check().is_err());
        fs::copy(&kernel, base.join("vmlinuz")).unwrap();
        check().unwrap();
        fs::write(base.join("pkgbase"), "linux").unwrap();
        assert!(check().is_err());
        fs::write(base.join("pkgbase"), "linux-lts").unwrap();
        fs::write(base.join("modules.dep"), "").unwrap();
        assert!(check().is_err());
    }
}
