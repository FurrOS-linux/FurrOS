use crate::view::Controller;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const LOADER_INFO: &str =
    "sys/firmware/efi/efivars/LoaderInfo-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const HELPER: &str = "/usr/lib/furros/ssh-setup";
const CENTER: &str = "/usr/local/bin/furros-control-center";
fn executable(path: &str) -> bool {
    Path::new(path)
        .metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn furrboot(root: &Path) -> bool {
    if !root.join("usr/bin/furrboot-theme").is_file()
        || !fs::read_to_string(root.join("sys/firmware/efi/fw_platform_size"))
            .is_ok_and(|s| s.trim() == "64")
    {
        return false;
    }
    let Ok(data) = fs::read(root.join(LOADER_INFO)) else {
        return false;
    };
    if !(6..=65536).contains(&data.len()) || data.len() % 2 != 0 {
        return false;
    }
    let words: Vec<_> = data[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    String::from_utf16(&words).is_ok_and(|name| name.starts_with("FurrBoot "))
}
fn language(text: &str, lang: &str) -> Value {
    let words: Value = serde_json::from_str(text).expect("packaged translations");
    words.get(lang).unwrap_or(&words["en"]).to_owned()
}

fn words(lang: &str, show_boot: bool) -> Value {
    let mut tour = language(include_str!("tour.json"), lang);
    if !show_boot {
        tour["pages"]
            .as_array_mut()
            .expect("pages")
            .retain(|p| p[0] != "slides/furrboot.png");
    }
    tour["help"] = json!(tour["help"]
        .as_str()
        .unwrap_or_default()
        .replace("{d}", "https://discord.gg/ZA3GuBYKwG")
        .replace("{t}", "https://t.me/FurrOS_Linux"));
    tour["updateLabel"] = language(include_str!("update_label.json"), lang);
    tour["ssh"] = language(include_str!("ssh_dialog.json"), lang);
    tour
}

pub struct Tour {
    tour: Value,
    page: usize,
}

impl Tour {
    pub fn from_args(args: &[String]) -> Result<Self, &'static str> {
        let flag = |name: &str| args.iter().any(|a| a == name);
        let mut tour = words(
            furros_locale::desktop(),
            flag("--all") || furrboot(Path::new("/")),
        );
        let mut page = 0;
        if let Some(i) = args.iter().position(|a| a == "--screenshot") {
            tour["screenshot"] = json!(args.get(i + 1).ok_or("missing screenshot path")?);
            if let Some(s) = args.get(i + 2).filter(|s| !s.starts_with("--")) {
                page = s.parse::<i32>().map_err(|_| "invalid page")?.max(0) as usize;
            }
        }
        let root = std::env::var_os("FURROS_ROOT")
            .map_or_else(|| std::path::PathBuf::from("/"), Into::into);
        tour["assets"] = json!(root.join("usr/share/furros"));
        tour["noSchool"] = json!(flag("--no-school"));
        if executable(CENTER) {
            tour["center"] = json!(CENTER);
        }
        if !Path::new("/run/archiso").exists()
            && !Path::new("/usr/share/furros/ubuntu-live").exists()
            && executable(HELPER)
        {
            tour["helper"] = json!(HELPER);
        }
        let last = tour["pages"].as_array().unwrap().len() - 1;
        Ok(Self {
            tour,
            page: page.min(last),
        })
    }

    fn step(&mut self, delta: i32) -> Value {
        let last = self.tour["pages"].as_array().unwrap().len() - 1;
        let done = self.page == last && delta > 0;
        self.page = self.page.saturating_add_signed(delta as isize).min(last);
        json!({"page":self.page,"done":done,"back":self.page>0,"help":self.page==last,
               "next":self.tour[if self.page==last{"done"}else{"next"}]})
    }
}
impl Controller for Tour {
    fn event(&mut self, kind: &str, input: Value) -> Value {
        match kind {
            "boot" => self.tour.clone(),
            "prev" => self.step(-1),
            "next" => self.step(1),
            "page" => self.step(0),
            "status" => {
                let key = match input["code"].as_i64() {
                    Some(126 | 127) => "auth",
                    _ => input["status"]
                        .as_str()
                        .filter(|s| {
                            matches!(
                                *s,
                                "auth"
                                    | "busy"
                                    | "configured"
                                    | "firewall"
                                    | "key"
                                    | "local"
                                    | "network"
                                    | "packages"
                                    | "rollback"
                            )
                        })
                        .unwrap_or("system"),
                };
                json!({"message":self.tour["ssh"][key]})
            }
            _ => json!({}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_alone_does_not_decide_the_first_boot_help() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in ["usr/bin", "sys/firmware/efi/efivars"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        fs::write(root.join("usr/bin/furrboot-theme"), b"").unwrap();
        let width = root.join("sys/firmware/efi/fw_platform_size");
        for (size, loader, expect) in [
            ("32", "FurrBoot 1", false),
            ("64", "GRUB", false),
            ("64", "FurrBoot 1", true),
        ] {
            fs::write(&width, size).unwrap();
            let raw: Vec<u8> = [0u8; 4]
                .into_iter()
                .chain(loader.encode_utf16().flat_map(u16::to_le_bytes))
                .collect();
            fs::write(root.join(LOADER_INFO), raw).unwrap();
            assert_eq!(furrboot(root), expect);
        }
        fs::remove_file(root.join(LOADER_INFO)).unwrap();
        assert!(!furrboot(root));
    }
    #[test]
    fn languages_buttons_and_page_bounds() {
        for lang in ["ru", "en", "pl", "es", "de"] {
            for (show, count) in [(true, 4), (false, 3)] {
                let mut model = Tour {
                    tour: words(lang, show),
                    page: 0,
                };
                assert_eq!(model.tour["pages"].as_array().unwrap().len(), count);
                assert_eq!(model.step(-1)["page"], 0);
                assert!(!model.step(0)["back"].as_bool().unwrap());
                for _ in 1..count {
                    assert_eq!(model.step(1)["done"], false);
                }
                assert_eq!(model.step(0)["help"], true);
                assert_eq!(model.step(1)["done"], true);
                assert_eq!(model.step(-1)["page"], count - 2);
                for error in [
                    "auth",
                    "busy",
                    "configured",
                    "firewall",
                    "key",
                    "local",
                    "network",
                    "packages",
                    "rollback",
                    "system",
                ] {
                    assert!(model.tour["ssh"][error].is_string());
                }
            }
        }
    }
}
