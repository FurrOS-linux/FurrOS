//! Diagnostics only. A completed step never authorizes another disk operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Layout,
    Mounted,
    Downloaded,
    Base,
    Files,
    Configured,
    Account,
    Session,
    Loader,
    Audited,
    Released,
}

/// Identification hint only. Old installations and interrupted ones may share labels.
pub fn labeled(p: &serde_json::Value) -> bool {
    matches!(
        p["partlabel"].as_str(),
        Some("FurrOS" | "FurrOS-boot" | "FurrOS boot")
    ) || matches!(p["label"].as_str(), Some("FurrOS" | "FurrOS-boot"))
}

impl Step {
    pub fn code(self) -> &'static str {
        match self {
            Self::Layout => "layout",
            Self::Mounted => "mounted",
            Self::Downloaded => "downloaded",
            Self::Base => "base",
            Self::Files => "files",
            Self::Configured => "configured",
            Self::Account => "account",
            Self::Session => "session",
            Self::Loader => "loader",
            Self::Audited => "audited",
            Self::Released => "released",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        [
            Self::Layout,
            Self::Mounted,
            Self::Downloaded,
            Self::Base,
            Self::Files,
            Self::Configured,
            Self::Account,
            Self::Session,
            Self::Loader,
            Self::Audited,
            Self::Released,
        ]
        .into_iter()
        .find(|step| step.code() == code)
    }
}
