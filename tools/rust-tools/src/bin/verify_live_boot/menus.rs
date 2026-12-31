//! Match the shipped SYSLINUX and systemd-boot entries, including the medium UUID.
use anyhow::{ensure, Context, Result};

pub const ENTRIES: &[(&str, &str)] = &[
    ("arch", "01-archiso-linux.conf"),
    ("archspeech", "02-archiso-speech-linux.conf"),
    ("archsoftware", "03-archiso-linux-software.conf"),
    ("archsafe", "04-archiso-linux-safe.conf"),
    ("archconsole", "05-archiso-linux-console.conf"),
    ("archlts", "06-archiso-linux-lts.conf"),
    ("archia32", "07-archiso-linux-ia32.conf"),
    ("archia32lts", "08-archiso-linux-ia32-lts.conf"),
];

fn values<'a>(s: &'a str, key: &'static str) -> impl Iterator<Item = &'a str> {
    s.lines().filter_map(move |line| {
        let (k, v) = line.trim().split_once(char::is_whitespace)?;
        k.eq_ignore_ascii_case(key).then(|| v.trim())
    })
}

pub fn one<'a>(s: &'a str, key: &'static str) -> Result<&'a str> {
    let mut list = values(s, key);
    let value = list.next().with_context(|| format!("Missing {key}"))?;
    ensure!(list.next().is_none(), "Multiple {key} settings");
    Ok(value)
}

pub fn defaults(bios: &str, efi: &str) -> Result<()> {
    ensure!(
        one(bios, "DEFAULT")? == "arch"
            && values(bios, "INCLUDE").any(|x| x == "archiso_sys-linux.cfg"),
        "Missing standard BIOS menu"
    );
    ensure!(
        one(efi, "default")? == ENTRIES[0].1,
        "Incorrect UEFI default"
    );
    for config in [bios, efi] {
        ensure!(
            one(config, "timeout")?.parse::<u32>()? > 0,
            "Boot menu cannot be hidden"
        );
    }
    Ok(())
}

pub fn bios(text: &str, name: &str) -> Result<String> {
    let mut found = false;
    let mut selected = false;
    let mut result = String::new();
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        if words
            .next()
            .is_some_and(|x| x.eq_ignore_ascii_case("LABEL"))
        {
            selected = words.next() == Some(name);
            if selected {
                ensure!(
                    !found && words.next().is_none(),
                    "Invalid or duplicate BIOS label {name}"
                );
                found = true;
            }
        } else if selected {
            result.push_str(line);
            result.push('\n');
        }
    }
    ensure!(found, "Missing BIOS label {name}");
    Ok(result)
}

pub fn ia32(name: &str) -> bool {
    matches!(name, "archia32" | "archia32lts")
}

pub fn check(text: &str, name: &str, legacy: bool, uuid: &str) -> Result<()> {
    let suffix = if matches!(name, "archlts" | "archia32lts") {
        "-lts"
    } else {
        ""
    };
    if ia32(name) {
        ensure!(
            !legacy && one(text, "architecture")?.eq_ignore_ascii_case("IA32"),
            "Missing IA32 architecture restriction in {name}"
        );
    } else {
        ensure!(
            values(text, "architecture").next().is_none(),
            "Restricted default architecture in {name}"
        );
    }
    ensure!(
        one(text, "linux")? == format!("/arch/boot/x86_64/vmlinuz-linux{suffix}"),
        "Wrong Live kernel in {name}"
    );
    ensure!(
        one(text, "initrd")? == format!("/arch/boot/x86_64/initramfs-linux{suffix}.img"),
        "Wrong Live initramfs in {name}"
    );
    let options = one(text, if legacy { "append" } else { "options" })?;
    let fields = options.split_ascii_whitespace().collect::<Vec<_>>();
    let has = |value: &str| fields.contains(&value);
    let exact = |key: &str, val: &str| {
        fields
            .iter()
            .copied()
            .filter(|v| v.starts_with(key))
            .eq([val])
    };
    ensure!(
        exact("archisobasedir=", "archisobasedir=arch")
            && exact("archisosearchuuid=", &format!("archisosearchuuid={uuid}")),
        "Wrong media UUID or base directory in {name}"
    );
    let recovery = !matches!(name, "arch" | "archspeech");
    let efi = fields
        .iter()
        .filter_map(|s| s.strip_prefix("efi="))
        .flat_map(|x| x.split(','))
        .any(|p| p == "noruntime");
    ensure!(
        efi == ia32(name)
            && (!ia32(name) || exact("efi=", "efi=noruntime"))
            && has("nomodeset") == matches!(name, "archsafe" | "archconsole")
            && has("furros.live=safe") == matches!(name, "archsoftware" | "archsafe")
            && has("systemd.unit=multi-user.target") == (name == "archconsole")
            && has("accessibility=on") == (name == "archspeech")
            && has("plymouth.enable=0") == recovery
            && (!recovery || (!has("quiet") && !has("splash"))),
        "Wrong boot mode in {name}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const LTS: &str = "LABEL archlts\nLINUX /arch/boot/x86_64/vmlinuz-linux-lts\nINITRD /arch/boot/x86_64/initramfs-linux-lts.img\nAPPEND archisobasedir=arch archisosearchuuid=ABC plymouth.enable=0\n";
    #[test]
    fn lts_needs_its_own_image_and_correct_uuid() {
        let s = bios(LTS, "archlts").unwrap();
        check(&s, "archlts", true, "ABC").unwrap();
        for bad in [
            s.replace("-lts.img", ".img"),
            s.replace("linux-lts\n", "linux\n"),
            s.replace("ABC", "ABC archisosearchuuid=DEF"),
            s.replace("ABC", "ABC quiet"),
            s.replace("ABC", "ABC efi=noruntime"),
            s.replace("ABC", "ABC nomodeset"),
            s.replace("INITRD", "INITRD /missing\nINITRD"),
        ] {
            assert!(check(&bad, "archlts", true, "ABC").is_err(), "{bad}");
        }
        assert!(check(&s, "archlts", true, "DEF").is_err());
    }
    #[test]
    fn bios_labels_cannot_borrow_the_next_initrd() {
        assert!(bios(&format!("{LTS}{LTS}"), "archlts").is_err());
        let s = bios(&LTS.replace("INITRD", "LABEL arch\nINITRD"), "archlts").unwrap();
        assert!(check(&s, "archlts", true, "ABC").is_err());
        assert!(bios(LTS, "arch").is_err());
    }
    #[test]
    fn ia32_never_changes_regular_boot() {
        let mixed_lts = LTS
            .replace("LABEL archlts", "architecture IA32")
            .replace("APPEND", "options")
            .replace("ABC", "ABC efi=noruntime");
        check(&mixed_lts, "archia32lts", false, "ABC").unwrap();
        assert!(check(&mixed_lts, "archia32", false, "ABC").is_err());
        assert!(check(&mixed_lts, "archia32lts", true, "ABC").is_err());
        for bad in [
            mixed_lts.replace("IA32", "x64"),
            mixed_lts.replace("architecture IA32\n", ""),
            mixed_lts.replace("IA32", "IA32\narchitecture IA32"),
            mixed_lts.replace("-lts.img", ".img"),
            mixed_lts.replace("efi=noruntime", "efi=noruntime efi=runtime"),
            mixed_lts.replace("efi=noruntime", ""),
        ] {
            assert!(check(&bad, "archia32lts", false, "ABC").is_err(), "{bad}");
        }
        let s = mixed_lts.replace("-lts", "");
        check(&s, "archia32", false, "ABC").unwrap();
        assert!(check(&s, "arch", false, "ABC").is_err());
        assert!(check(&s.replace("efi=noruntime", ""), "archia32", false, "ABC").is_err());
        let legacy = "DEFAULT arch\nTIMEOUT 150\nINCLUDE archiso_sys-linux.cfg";
        let efi = "default 01-archiso-linux.conf\ntimeout 15";
        defaults(legacy, efi).unwrap();
        assert!(defaults(legacy, &efi.replace("15", "0")).is_err());
        assert!(defaults(legacy, &efi.replace(ENTRIES[0].1, ENTRIES[6].1)).is_err());
    }
}
