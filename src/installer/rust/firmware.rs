//! A 64-bit processor may have a 32-bit EFI implementation.
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Firmware {
    Bios,
    Ia32,
    X64,
}

fn platform(size: &str) -> Result<Firmware, &'static str> {
    match size.trim() {
        "32" => Ok(Firmware::Ia32),
        "64" => Ok(Firmware::X64),
        _ => Err("unknown EFI firmware width"),
    }
}

pub fn detect() -> Result<Firmware, &'static str> {
    let dir = Path::new("/sys/firmware/efi");
    if !dir.try_exists().map_err(|_| "cannot inspect firmware")? {
        return Ok(Firmware::Bios);
    }
    platform(
        &std::fs::read_to_string(dir.join("fw_platform_size"))
            .map_err(|_| "cannot read EFI firmware width")?,
    )
}

pub const IA32_VARIABLE_ERROR: &str = "IA32 EFI variable enumeration failed at boot";

pub fn runtime_failed() -> bool {
    Path::new("/run/furros-ia32-runtime-error").exists()
}

pub fn for_install() -> Result<Firmware, &'static str> {
    let firmware = detect()?;
    if firmware == Firmware::Ia32 && runtime_failed() {
        return Err(IA32_VARIABLE_ERROR);
    }
    // The Casper image currently provides only the x64 EFI loader.
    if firmware == Firmware::Ia32
        && (Path::new("/usr/share/furros/ubuntu-live").exists()
            || !Path::new("/usr/lib/grub/i386-efi/modinfo.sh").is_file())
    {
        return Err("this medium has no 32-bit EFI bootloader");
    }
    Ok(firmware)
}

// An existing ESP may have another loader in EFI/BOOT. A shared install
// therefore needs firmware services even when the Live image booted via EFI.
// Check both sets of mount flags without creating a test variable.
fn variables_writable(info: &str) -> bool {
    let writable = |options: &str| {
        options.split(',').any(|o| o == "rw") && !options.split(',').any(|o| o == "ro")
    };
    let mut entries = info.lines().filter_map(|line| {
        let (mount, fs) = line.split_once(" - ")?;
        let mut fields = mount.split_ascii_whitespace().skip(3);
        let root = fields.next()?;
        if fields.next()? != "/sys/firmware/efi/efivars" {
            return None;
        }
        let mut device = fs.split_ascii_whitespace();
        Some(
            root == "/"
                && writable(fields.next().unwrap_or_default())
                && device.next() == Some("efivarfs")
                && writable(device.nth(1).unwrap_or_default()),
        )
    });
    entries.next() == Some(true) && entries.next().is_none()
}

impl Firmware {
    pub fn require_shared(self) -> Result<(), &'static str> {
        if self == Firmware::Ia32 && runtime_failed() {
            return Err(IA32_VARIABLE_ERROR);
        }
        if self == Firmware::Bios {
            return Err("UEFI is required for shared installs");
        }
        let info = std::fs::read("/proc/self/mountinfo").map_err(|_| "cannot read EFI mounts")?;
        if !variables_writable(&String::from_utf8_lossy(&info)) {
            return Err(
                "shared EFI requires writable firmware variables. Restart Live in normal UEFI mode",
            );
        }
        Ok(())
    }
}

#[test]
fn existing_esp_needs_a_writable_efivarfs() {
    let good = "18 17 0:15 / /sys/firmware/efi/efivars rw,nosuid shared:5 - efivarfs efivarfs rw";
    assert!(variables_writable(good));
    assert!(variables_writable(&format!(
        "1 2 0:1 / /sys ro - sysfs sysfs ro\n{good}"
    )));
    for bad in [
        String::new(),
        good.replace("rw,nosuid", "ro,nosuid"),
        good.replace("efivarfs rw", "efivarfs ro"),
        good.replace("efivarfs ", "tmpfs "),
        good.replace("/efivars ", "/efivars2 "),
        good.replace(" / /sys", " /other /sys"),
        good.replace(" - ", " "),
        format!("{good}\n{good}"),
    ] {
        assert!(!variables_writable(&bad));
    }
    assert!(Firmware::Bios.require_shared().is_err());
}

#[test]
fn firmware_width_is_independent_of_cpu_and_fails_closed() {
    assert_eq!(platform("32\n"), Ok(Firmware::Ia32));
    assert_eq!(platform("64\n"), Ok(Firmware::X64));
    for size in ["", "16", "x86_64", "32 64"] {
        assert!(platform(size).is_err());
    }
}
