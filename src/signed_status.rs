//! Interpret --status-fd independently of the translated diagnostic output.
//! Callers must also require a successful exit from gpgv.
pub fn signed_by(status: &str, primary: &str) -> bool {
    if primary.len() != 40 || !primary.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let mut matched = false;
    for line in status.lines().filter_map(|s| s.strip_prefix("[GNUPG:] ")) {
        let mut row = line.split_ascii_whitespace();
        match row.next() {
            Some(
                "BADSIG" | "ERRSIG" | "EXPSIG" | "EXPKEYSIG" | "REVKEYSIG" | "KEYEXPIRED"
                | "KEYREVOKED" | "NO_PUBKEY" | "NODATA" | "FAILURE",
            ) => return false,
            Some("VALIDSIG") => {
                let fields: Vec<_> = row.collect();
                if matched
                    || !(9..=10).contains(&fields.len())
                    || (fields[0] != primary && fields.get(9) != Some(&primary))
                {
                    return false;
                }
                matched = true;
            }
            _ => {}
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primary_or_linked_subkey_once() {
        let key = "0".repeat(40);
        let sub = "1".repeat(40);
        let row = format!("[GNUPG:] VALIDSIG {sub} 2026-12-29 1 0 4 0 1 8 00");
        assert!(signed_by(&row, &sub));
        assert!(!signed_by(&row, &key));
        let linked = format!("{row} {key}");
        assert!(signed_by(&linked, &key));
        assert!(!signed_by(&format!("{linked}\n{linked}"), &key));
        assert!(!signed_by(
            &format!("[GNUPG:] EXPKEYSIG bad\n{linked}"),
            &key
        ));
        assert!(!signed_by(&format!("{linked}\n[GNUPG:] VALIDSIG"), &key));
        assert!(!signed_by(&format!("message {linked}"), &key));
    }
}
