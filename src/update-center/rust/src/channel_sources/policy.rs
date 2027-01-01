//! Release preferences apply only to FurrOS. Arch, APT, AUR and Flatpak
//! keep their own configuration. Store the preference and active sources
//! together, under the same channel lock and rollback as the signed indexes.
use super::{err, Result, Sources, APT_LIST, ARCH_LIST, GITHUB};

const MARKER: &str = "# FurrOS-Channel: ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Testing,
    Latest,
}

impl Channel {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "stable" => Ok(Self::Stable),
            "testing" => Ok(Self::Testing),
            "latest" => Ok(Self::Latest),
            _ => Err(err("Expected stable, testing or latest.")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Testing => "testing",
            Self::Latest => "latest",
        }
    }

    pub fn accepts(self, testing: bool) -> bool {
        self == Self::Latest || testing == (self == Self::Testing)
    }

    pub fn current(files: &Sources, urls: &[String]) -> Result<Self> {
        let bytes = files.get(ARCH_LIST).or_else(|| files.get(APT_LIST));
        if let Some(Some(raw)) = bytes {
            if let Some(value) = marker(raw)?.0 {
                return Ok(value);
            }
        }
        // A pre-selector Beta 5 / RC installation must not hop to stable.
        // Old public releases with the historical beta.4.x scheme stay stable.
        Ok(if urls.iter().any(|url| testing_tag(repository_tag(url))) {
            Self::Testing
        } else {
            Self::Stable
        })
    }

    pub fn sources(self, base: &str, urls: &[String]) -> Sources {
        let mut files = super::source_data(base, urls);
        let path = if base == "arch" { ARCH_LIST } else { APT_LIST };
        let mut out = format!("{MARKER}{}\n", self.name()).into_bytes();
        out.extend_from_slice(files[path].as_deref().expect("managed source"));
        files.insert(path.into(), Some(out));
        files
    }
}

pub(super) fn marker(raw: &[u8]) -> Result<(Option<Channel>, &[u8])> {
    let text = std::str::from_utf8(raw)?;
    let mut selected = None;
    let mut body = raw;
    if text.starts_with(MARKER) {
        let (first, rest) = text
            .split_once('\n')
            .ok_or_else(|| err("Incomplete channel setting."))?;
        selected = Some(Channel::parse(&first[MARKER.len()..])?);
        body = rest.as_bytes();
    }
    if std::str::from_utf8(body)?
        .lines()
        .any(|l| l.trim_start().starts_with("# FurrOS-Channel"))
    {
        return Err(err("Invalid or duplicate FurrOS channel setting."));
    }
    Ok((selected, body))
}

pub fn repository_tag(url: &str) -> &str {
    if let Some(t) = url.strip_prefix(GITHUB) {
        return t;
    }
    match url.split_once("/repo/").map(|(_, tail)| tail) {
        Some("x86_64" | "apt/amd64") | None => "",
        Some(tail) => tail.split('/').next().unwrap_or(""),
    }
}

pub fn testing_tag(tag: &str) -> bool {
    let t = tag.strip_prefix('v').unwrap_or(tag).to_ascii_lowercase();
    t.split(['-', '_']).any(|s| {
        s.starts_with("rc")
            || s.starts_with("alpha")
            || s.starts_with("test")
            || s.starts_with("preview")
            || s.starts_with("nightly")
            || s == "dev"
            || s.starts_with("beta") && !s.starts_with("beta.4.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_round_trip_with_sources() {
        for base in ["arch", "ubuntu"] {
            let urls = vec![format!("{GITHUB}v1.0-beta5")];
            for channel in [Channel::Stable, Channel::Testing, Channel::Latest] {
                let files = channel.sources(base, &urls);
                assert_eq!(Channel::current(&files, &urls).unwrap(), channel);
                assert_eq!(Channel::parse(channel.name()).unwrap(), channel);
                let key = if base == "arch" { ARCH_LIST } else { APT_LIST };
                let original = super::super::source_data(base, &urls);
                assert_eq!(
                    marker(files[key].as_ref().unwrap()).unwrap().1,
                    original[key].as_ref().unwrap()
                );
            }
        }
    }
    #[test]
    fn existing_installs_have_safe_defaults() {
        for url in [
            "https://furros.xyz/repo/x86_64",
            "https://furros.ru/repo/1.0-beta.4.7/x86_64",
            "https://furros.online/repo/1.0/apt/amd64",
        ] {
            assert_eq!(
                Channel::current(&Sources::new(), &[url.into()]).unwrap(),
                Channel::Stable
            );
        }
        for tag in [
            "v1.0-beta5",
            "1.0-beta6",
            "1.0-beta.4.7-rc2",
            "1.0-rc1",
            "nightly",
            "1.0-preview",
        ] {
            let url = format!("{GITHUB}{tag}");
            assert_eq!(
                Channel::current(&Sources::new(), &[url]).unwrap(),
                Channel::Testing
            );
        }
        assert_eq!(
            Channel::current(&Sources::new(), &[]).unwrap(),
            Channel::Stable
        );
    }
    #[test]
    fn damaged_settings_are_never_treated_as_a_different_mode() {
        for s in [
            "# FurrOS-Channel: bad\n",
            "# FurrOS-Channel: stable\n# FurrOS-Channel: latest\n",
            "# FurrOS-Channel: testing",
            "# FurrOS-Channel: \n",
            "# FurrOS-Channel: stable --latest\n",
        ] {
            assert!(marker(s.as_bytes()).is_err());
        }
        assert!(Channel::parse("https://furros.xyz").is_err());
    }
}
