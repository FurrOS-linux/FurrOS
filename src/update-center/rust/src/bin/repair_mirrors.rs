//! Extend only stock, single-source Arch sections. Keep comments, duplicate
//! sections and user-selected servers byte-for-byte, even on non-UTF8 systems.
use furros_update_tools::{checked_read, err, Result};
use regex::bytes::Regex;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
};

fn repaired(input: &[u8]) -> Vec<u8> {
    let section = Regex::new(r"(?m-u)^[ \t]*\[([^\]\r\n]+)\][ \t]*(?:#[^\r\n]*)?\r?\n").unwrap();
    let source =
        Regex::new(r"(?m-u)^[ \t]*(?:Include|Server|CacheServer)[ \t]*=[^\r\n]*(?:\r?\n|\z)")
            .unwrap();
    let stock = Regex::new(r"(?-u)^[ \t]*Server[ \t]*=[ \t]*https://geo\.mirror\.pkgbuild\.com/\$repo/os/\$arch[ \t]*(?:#[^\r\n]*)?$").unwrap();
    let headers: Vec<_> = section.captures_iter(input).collect();
    let mut result = Vec::with_capacity(input.len());
    let mut cursor = 0;
    for (i, header) in headers.iter().enumerate() {
        let name = &header[1];
        if !matches!(name, b"core" | b"extra" | b"multilib")
            || headers.iter().filter(|h| &h[1] == name).count() != 1
        {
            continue;
        }
        let start = header.get(0).unwrap().end();
        let end = headers
            .get(i + 1)
            .map_or(input.len(), |h| h.get(0).unwrap().start());
        let mut sources = source.find_iter(&input[start..end]);
        let Some(line) = sources.next() else { continue };
        let row = line.as_bytes();
        let row = row.strip_suffix(b"\n").unwrap_or(row);
        let row = row.strip_suffix(b"\r").unwrap_or(row);
        if sources.next().is_some() || !stock.is_match(row) {
            continue;
        }
        result.extend_from_slice(&input[cursor..start + line.start()]);
        result.extend_from_slice(b"Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n");
        result.extend_from_slice(row);
        result.extend_from_slice(
            b"\nServer = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n",
        );
        cursor = start + line.end();
    }
    result.extend_from_slice(&input[cursor..]);
    result
}

fn replace(path: &Path, old: &[u8], new: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| err("missing config directory"))?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(new)?;
    let permissions = fs::symlink_metadata(path)?.permissions().mode() & 0o777;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(permissions))?;
    file.as_file().sync_all()?;
    if checked_read(path)?.as_deref() != Some(old) {
        return Err(err("pacman.conf changed during mirror repair"));
    }
    file.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 1 || !matches!(args[0].as_str(), "print" | "apply") {
        return Err(err("usage: repair_mirrors print|apply < /etc/pacman.conf"));
    }
    let mut raw = Vec::new();
    io::stdin().read_to_end(&mut raw)?;
    let new = repaired(&raw);
    if args[0] == "print" {
        io::stdout().write_all(&new)?;
    } else if new != raw {
        if !furros_update_tools::root() {
            return Err(err("mirror repair requires root"));
        }
        replace(Path::new("/etc/pacman.conf"), &raw, &new)?;
    }
    Ok(())
}

fn main() {
    furros_update_tools::show_version!();
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GEO: &str = "Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch";

    #[test]
    fn only_unique_arch_sections_without_other_sources() {
        let raw = format!("[core]\n{GEO}\n[extra]\n{GEO}\nInclude=custom\n[multilib]\n{GEO}\n[multilib]\n{GEO}\n[furros]\n{GEO}");
        let fixed = repaired(raw.as_bytes());
        assert_eq!(fixed, repaired(&fixed));
        let out = String::from_utf8(fixed).unwrap();
        assert_eq!(out.matches("fastly.mirror").count(), 1);
        assert!(out.ends_with(raw.split_at(raw.find("[extra]").unwrap()).1));
        for other in ["Server=custom", "Include = foo", " CacheServer = custom"] {
            let input = format!("[core]\n{other}\n{GEO}");
            assert_eq!(repaired(input.as_bytes()), input.as_bytes());
        }
    }

    #[test]
    fn comments_and_missing_newlines() {
        let raw = format!("  [extra] # notes\r\n# Include = custom\r\n\t{GEO}\t# End");
        let out = repaired(&[b"# \xff\n".as_slice(), raw.as_bytes()].concat());
        assert!(out.starts_with(
            b"# \xff\n  [extra] # notes\r\n# Include = custom\r\nServer = https://fastly."
        ));
        assert!(out.ends_with(
            b"# End\nServer = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n"
        ));
    }

    #[test]
    fn stale_input_or_a_symlink_never_replaces_the_file() {
        let temp = tempfile::tempdir().unwrap();
        let conf = temp.path().join("pacman.conf");
        let link = temp.path().join("alternate");
        fs::write(&conf, b"changed").unwrap();
        fs::set_permissions(&conf, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&conf, &link).unwrap();
        assert!(replace(&conf, b"old", b"new").is_err());
        assert!(replace(&link, b"changed", b"new").is_err());
        assert_eq!(fs::read(&conf).unwrap(), b"changed");
        assert!(link.is_symlink());
        replace(&conf, b"changed", b"new").unwrap();
        assert_eq!(fs::read(&conf).unwrap(), b"new");
        assert_eq!(
            fs::metadata(conf).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}
