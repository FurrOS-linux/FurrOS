//! Generate graphics, console and LTS fallbacks for the staged Arch ISO.
use anyhow::{bail, ensure, Context, Result};
use regex::{Captures, Regex};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const ENTRIES: [(&str, &str, &str); 4] = [
    (
        "software",
        "software graphics (KMS)",
        "furros.live=safe plymouth.enable=0",
    ),
    (
        "safe",
        "safe graphics (nomodeset)",
        "nomodeset furros.live=safe plymouth.enable=0",
    ),
    (
        "console",
        "recovery console",
        "nomodeset plymouth.enable=0 systemd.unit=multi-user.target",
    ),
    ("lts", "LTS kernel", "plymouth.enable=0"),
];

// Only mixed-mode machines need this entry. On these systems Linux can
// stop in EFI runtime setup before the first initramfs message appears.
const COMPAT: &str = "efi=noruntime plymouth.enable=0";
const IA32: [(&str, &str, &str); 2] = [
    ("ia32", "32-bit UEFI compatibility", COMPAT),
    ("ia32-lts", "32-bit UEFI compatibility (LTS)", COMPAT),
];

fn ia32(name: &str) -> bool {
    IA32.iter().any(|e| e.0 == name)
}

fn boot_line(line: &str, options: &str) -> String {
    let mut result = String::new();
    let mut end = 0;
    for m in Regex::new(r"\s+(?:quiet|splash|loglevel=\d+)")
        .unwrap()
        .find_iter(line)
    {
        if line[m.end()..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
        {
            result.push_str(&line[end..m.start()]);
            end = m.end();
        }
    }
    result.push_str(&line[end..]);
    format!("{result} {options}")
}

// Change only complete path suffixes; retain the profile's boot directory,
// placeholders, UUIDs, loopback and microcode arguments.
fn select_kernel(entry: &str, name: &str) -> Result<String> {
    if !matches!(name, "lts" | "ia32-lts") {
        return Ok(entry.to_owned());
    }
    let mut result = String::new();
    let (mut kernels, mut images) = (0, 0);
    for chunk in entry.split_inclusive(char::is_whitespace) {
        let word = chunk.trim_end();
        if let Some(prefix) = word.strip_suffix("/vmlinuz-linux") {
            result.push_str(prefix);
            result.push_str("/vmlinuz-linux-lts");
            kernels += 1;
        } else if let Some(prefix) = word.strip_suffix("/initramfs-linux.img") {
            result.push_str(prefix);
            result.push_str("/initramfs-linux-lts.img");
            images += 1;
        } else {
            result.push_str(word);
        }
        result.push_str(&chunk[word.len()..]);
    }
    ensure!(
        (kernels, images) == (1, 1),
        "unexpected kernel or initramfs path in the archiso profile"
    );
    Ok(result)
}

fn variants(block: &str, title: &Regex, options: &Regex, syslinux: bool) -> Result<Vec<String>> {
    ensure!(
        title.find_iter(block).count() == 1 && options.find_iter(block).count() == 1,
        "expected one title and one kernel command line"
    );
    ENTRIES
        .into_iter()
        .chain(IA32)
        .filter(|(name, _, _)| !syslinux || !ia32(name))
        .map(|(name, label, args)| {
            // Legacy BIOS may leave only a text console after nomodeset.
            // VBE 800x600, 16 bpp fits a 1 MiB adapter. Keep custom modes.
            let vbe = syslinux
                && name == "safe"
                && !block
                    .split_ascii_whitespace()
                    .any(|s| s.starts_with("vga="));
            let (label, prefix) = if vbe {
                ("safe graphics (800x600)", "vga=0x314 ")
            } else {
                (label, "")
            };
            let text = title.replace(block, |c: &Captures| {
                format!("{} - {label}{}", &c[1], c.get(2).map_or("", |s| s.as_str()))
            });
            let text = options.replace(&text, |c: &Captures| {
                boot_line(&c[1], &format!("{prefix}{args}"))
            });
            select_kernel(&text, name)
        })
        .collect()
}
fn bios(text: &str) -> Result<String> {
    let label = Regex::new(r"(?m)^LABEL \S+")?;
    let first = label.find(text).context("no BIOS LABEL")?;
    let end = Regex::new(r"(?m)^(?:LABEL |# )")?
        .find(&text[first.end()..])
        .map(|m| first.end() + m.start())
        .unwrap_or(text.len());
    let mut entries = variants(
        &text[first.start()..end],
        &Regex::new(r"(?m)^([^\S\n]*MENU LABEL [^\n]*)$")?,
        &Regex::new(r"(?m)^([^\S\n]*APPEND [^\n]*)$")?,
        true,
    )?;
    let help = Regex::new(r"(?ms)^[ \t]*TEXT HELP[ \t]*\n.*?^[ \t]*ENDTEXT[ \t]*$")?;
    for (entry, (name, _, _)) in entries.iter_mut().zip(ENTRIES) {
        let key = format!("LABEL arch{name}");
        ensure!(!text.lines().any(|l| l.trim() == key), "duplicate {key}");
        *entry = label
            .replace(entry.trim_end_matches('\n'), key)
            .into_owned();
        let hint = match name {
            "software" => "Keep the display driver and use software rendering.\nIf the screen goes blank, restart and choose safe graphics.",
            "safe" => "Use the BIOS display without kernel mode setting (nomodeset).\nNo picture? Try software graphics or the recovery console.",
            "console" => "Start in text mode without the graphical installer.\nRun furros-live-report for a diagnostic summary.",
            "lts" => "Try the long-term support kernel if the normal entry freezes.\nChoose the kernel for your installed system in the installer.",
            _ => continue,
        };
        if help.is_match(entry) {
            *entry = help
                .replace(entry, format!("TEXT HELP\n{hint}\nENDTEXT"))
                .into_owned();
        }
    }
    Ok(format!(
        "{}\n\n{}\n\n{}",
        text[..end].trim_end_matches('\n'),
        entries.join("\n\n"),
        &text[end..]
    ))
}
fn grub(text: &str) -> Result<String> {
    let first = Regex::new(r"(?ms)^menuentry [^\n]*--id 'archlinux' \{\n.*?^\}\n")?
        .find(text)
        .context("missing GRUB archlinux menu entry")?;
    let mut entries = variants(
        first.as_str(),
        &Regex::new(r#"^(menuentry "[^"]*)(")"#)?,
        &Regex::new(r"(?m)^([^\S\n]*linux(?:efi)? [^\n]*)$")?,
        false,
    )?;
    for (entry, (name, _, _)) in entries.iter_mut().zip(ENTRIES.into_iter().chain(IA32)) {
        let key = format!("--id 'archlinux-{name}'");
        ensure!(!text.contains(&key), "duplicate {key}");
        *entry = entry.replacen("--id 'archlinux'", &key, 1);
        if ia32(name) {
            *entry = format!(
                "if [ \"$grub_platform\" = efi -a \"$grub_cpu\" = i386 ]; then\n{entry}fi\n"
            );
        }
    }
    Ok(format!(
        "{}\n{}{}",
        &text[..first.end()],
        entries.join("\n"),
        &text[first.end()..]
    ))
}
fn stage(root: &Path) -> Result<()> {
    let mut files: Vec<(PathBuf, String)> = vec![];
    let e = root.join("efiboot/loader/entries/01-archiso-linux.conf");
    if e.try_exists()? {
        let template = fs::read_to_string(&e)?.replace("\r\n", "\n");
        let titles = Regex::new(r"(?m)^(title[^\S\n]+[^\n]*)$")?;
        let sort = Regex::new(r"(?m)^sort-key[^\S\n]+[^\n]*$")?;
        let opts = Regex::new(r"(?m)^(options[^\S\n]+[^\n]*)$")?;
        let architecture = Regex::new(r"(?m)^architecture[^\S\n]+[^\n]*\n?")?;
        for (i, (entry, (name, _, _))) in variants(&template, &titles, &opts, false)?
            .iter()
            .zip(ENTRIES.into_iter().chain(IA32))
            .enumerate()
        {
            let n = i + 3;
            let mut item = sort
                .replace_all(entry, format!("sort-key {n:02}"))
                .into_owned();
            if ia32(name) {
                item = format!("architecture IA32\n{}", architecture.replace_all(&item, ""));
            }
            files.push((
                e.with_file_name(format!("{n:02}-archiso-linux-{name}.conf")),
                item,
            ));
        }
    }
    let f = root.join("syslinux/archiso_sys-linux.cfg");
    let mut messages = vec![];
    if f.try_exists()? {
        files.push((
            f.clone(),
            bios(&fs::read_to_string(&f)?.replace("\r\n", "\n"))?,
        ));
        messages.push("bios: safe, recovery and LTS entries".to_string());
    }
    for name in ["grub.cfg", "loopback.cfg"] {
        let file = root.join("grub").join(name);
        if file.try_exists()? {
            files.push((
                file.clone(),
                grub(&fs::read_to_string(&file)?.replace("\r\n", "\n"))?,
            ));
            messages.push(format!("grub: safe, recovery and LTS entries in {name}"));
        }
    }
    ensure!(!files.is_empty(), "no Arch ISO boot menu templates");
    for (p, s) in files {
        fs::write(&p, s).with_context(|| p.display().to_string())?;
    }
    for message in messages {
        println!("{message}");
    }
    Ok(())
}
fn main() -> Result<()> {
    let mut a = env::args().skip(1);
    let root = a.next().context("archiso profile directory required")?;
    if a.next().is_some() {
        bail!("Unexpected arguments")
    };
    stage(Path::new(&root))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_lts_and_software_boot() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        for dir in ["efiboot/loader/entries", "syslinux", "grub"] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        let args = "archisobasedir=arch quiet splash loglevel=3 archisosearchuuid=TEST";
        let e = base.join("efiboot/loader/entries/01-archiso-linux.conf");
        let s = base.join("syslinux/archiso_sys-linux.cfg");
        let g = base.join("grub/grub.cfg");
        let l = base.join("grub/loopback.cfg");
        fs::write(&e,format!("title    FurrOS\nsort-key 01\nlinux /vmlinuz-linux\ninitrd /initramfs-linux.img\noptions  {args}\n")).unwrap();
        fs::write(&s,format!("LABEL arch\nTEXT HELP\nNormal boot.\nENDTEXT\n  MENU LABEL FurrOS\n  LINUX /vmlinuz-linux\n  INITRD /initramfs-linux.img\n  APPEND {args}\n\nLABEL memtest\n")).unwrap();
        for path in [&g, &l] {
            fs::write(path,format!("menuentry \"FurrOS\" --id 'archlinux' {{\n linuxefi /vmlinuz-linux {args} img_loop=$iso_path\n initrd /initramfs-linux.img\n}}\n")).unwrap();
        }
        let orig = fs::read_to_string(&l).unwrap();
        fs::write(&l, orig.replace("/vmlinuz-linux", "/vmlinuz-other")).unwrap();
        assert!(stage(base).is_err());
        assert_eq!(fs::read_dir(e.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(&g).unwrap(), orig);
        fs::write(&l, orig).unwrap();
        stage(base).unwrap();
        let efi = [
            "01-archiso-linux.conf",
            "03-archiso-linux-software.conf",
            "04-archiso-linux-safe.conf",
            "05-archiso-linux-console.conf",
            "06-archiso-linux-lts.conf",
            "07-archiso-linux-ia32.conf",
            "08-archiso-linux-ia32-lts.conf",
        ]
        .map(|name| fs::read_to_string(e.with_file_name(name)).unwrap())
        .join("\n");
        assert!(efi.contains("sort-key 06"));
        let ia32 = fs::read_to_string(e.with_file_name("07-archiso-linux-ia32.conf")).unwrap();
        assert!(ia32.starts_with("architecture IA32\n"));
        assert!(ia32.contains("efi=noruntime") && ia32.contains("sort-key 07"));
        let mixed_lts =
            fs::read_to_string(e.with_file_name("08-archiso-linux-ia32-lts.conf")).unwrap();
        assert!(mixed_lts.starts_with("architecture IA32\n"));
        assert!(mixed_lts.contains("sort-key 08") && mixed_lts.contains("efi=noruntime"));
        assert!(
            mixed_lts.contains("linux /vmlinuz-linux-lts\n")
                && mixed_lts.contains("initrd /initramfs-linux-lts.img\n")
        );
        assert_eq!(efi.matches("architecture IA32").count(), 2);
        for p in [&g, &l] {
            let config = fs::read_to_string(p).unwrap();
            let mut blocks = config
                .split("if [ \"$grub_platform\" = efi -a \"$grub_cpu\" = i386 ]; then\n")
                .skip(1);
            for (name, _, _) in IA32 {
                let block = blocks.next().unwrap().split_once("\nfi\n").unwrap().0;
                assert!(block.contains(&format!("--id 'archlinux-{name}'")));
                assert!(block.contains("efi=noruntime"));
                assert!(block.contains("img_loop=$iso_path"));
                assert_eq!(block.contains("/vmlinuz-linux-lts"), name == "ia32-lts");
            }
            assert!(blocks.next().is_none());
        }
        let bios_config = fs::read_to_string(&s).unwrap();
        assert_eq!(bios_config.matches("vga=").count(), 1);
        assert_eq!(bios_config.matches("Normal boot.").count(), 1);
        assert_eq!(bios_config.matches("TEXT HELP").count(), 5);
        assert_eq!(bios_config.matches("ENDTEXT").count(), 5);
        assert!(bios_config.contains("Run furros-live-report"));
        assert!(bios_config.contains("restart and choose safe graphics"));
        for help in bios_config.split("TEXT HELP\n").skip(1) {
            let body = help.split_once("\nENDTEXT").unwrap().0;
            assert!(body.lines().count() <= 2);
            assert!(body.lines().all(|l| l.is_ascii() && l.len() <= 70));
        }
        assert!(bios_config.contains("vga=0x314 nomodeset furros.live=safe"));
        for other in [
            &efi,
            &fs::read_to_string(&g).unwrap(),
            &fs::read_to_string(&l).unwrap(),
        ] {
            assert!(!other.contains("vga="));
        }
        let custom = bios("LABEL arch\n  MENU LABEL Test\n  LINUX /vmlinuz-linux\n  INITRD /initramfs-linux.img\n  APPEND vga=0x311\n").unwrap();
        assert!(!custom.contains("vga=0x314"));
        assert!(!custom.contains("800x600"));
        for text in [
            efi,
            fs::read_to_string(s).unwrap(),
            fs::read_to_string(g).unwrap(),
            fs::read_to_string(l).unwrap(),
        ] {
            let lines = text
                .lines()
                .filter(|l| l.contains("archisobasedir="))
                .collect::<Vec<_>>();
            let legacy = text.starts_with("LABEL");
            assert_eq!(lines.len(), if legacy { 5 } else { 7 });
            assert_eq!(
                text.matches("efi=noruntime").count(),
                if legacy { 0 } else { 2 }
            );
            assert!(lines[0].contains(args));
            for (line, (_, _, flags)) in lines[1..].iter().zip(ENTRIES.into_iter().chain(IA32)) {
                assert!(line.ends_with(flags));
                assert!(line.contains("archisosearchuuid=TEST") && !line.contains(" quiet"));
                assert_eq!(
                    line.contains("img_loop=$iso_path"),
                    lines[0].contains("img_loop=")
                );
            }
            assert_eq!(
                text.matches("/vmlinuz-linux-lts").count(),
                if legacy { 1 } else { 2 }
            );
            assert_eq!(
                text.matches("/initramfs-linux-lts.img").count(),
                if legacy { 1 } else { 2 }
            );
        }
        assert!(stage(base).is_err());
    }
    #[test]
    fn options() {
        assert_eq!(
            boot_line("options root=x quiet splash loglevel=3 foo=bar", "new"),
            "options root=x foo=bar new"
        );
        assert_eq!(
            boot_line("options quietish splashscreen", "new"),
            "options quietish splashscreen new"
        )
    }
}
