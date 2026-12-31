pub use furros_locale::{supported, ui_lang};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locale_priority() {
        assert_eq!(supported("fr_FR:pl_PL:ru"), Some("pl"));
        assert_eq!(supported("C.UTF-8"), Some("en"));
        assert_eq!(supported(""), None);
    }
}
