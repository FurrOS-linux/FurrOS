use super::{json, strings, Result, Value};
use std::collections::HashSet;

fn fingerprint(text: &str) -> Result<String> {
    let f = text.trim();
    if f.len() != 40 || !f.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid signing key fingerprint");
    }
    Ok(f.to_ascii_uppercase())
}

pub fn key(p: &Value) -> Result<Value> {
    let f = fingerprint(p["fingerprint"].as_str().ok_or("missing signing key")?)?;
    let revoked: HashSet<_> = strings(&p["revoked"])?
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    if revoked.contains(&f) {
        return Err("revoked signing key");
    }
    Ok(json!(f))
}

pub fn certificate(p: &Value) -> Result<Value> {
    let f = key(p)?;
    let records = p["records"].as_str().ok_or("missing certificate")?;
    let mut primaries = 0;
    let mut awaiting = false;
    for line in records.lines() {
        let fields: Vec<_> = line.split(':').collect();
        match fields[0] {
            "pub" => {
                primaries += 1;
                awaiting = true;
            }
            "sub" if awaiting => return Err("missing primary fingerprint"),
            "fpr" if awaiting => {
                let primary = fingerprint(fields.get(9).ok_or("incomplete certificate")?)?;
                if f != primary {
                    return Err("certificate does not match pinned key");
                }
                awaiting = false;
            }
            _ => {}
        }
    }
    if primaries != 1 || awaiting {
        return Err("expected one primary signing key");
    }
    Ok(f)
}

pub fn signature(p: &Value) -> Result<Value> {
    let f = key(p)?;
    let revoked: HashSet<_> = strings(&p["revoked"])?
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    let mut valid = false;
    for line in p["status"]
        .as_str()
        .ok_or("missing signature status")?
        .lines()
    {
        let Some(status) = line.strip_prefix("[GNUPG:] ") else {
            continue;
        };
        let fields: Vec<_> = status.split_ascii_whitespace().collect();
        match fields.first().copied() {
            Some("VALIDSIG") => {
                if fields.len() < 11
                    || f != fingerprint(fields.last().ok_or("missing primary key")?)?
                    || revoked.contains(&fingerprint(fields[1])?)
                {
                    return Err("untrusted repository signature");
                }
                valid = true;
            }
            Some(
                "EXPSIG" | "EXPKEYSIG" | "REVKEYSIG" | "BADSIG" | "ERRSIG" | "NO_PUBKEY" | "NODATA"
                | "FAILURE",
            ) => return Err("invalid, expired or revoked repository signature"),
            _ => {}
        }
    }
    if !valid {
        return Err("no valid repository signature");
    }
    Ok(json!(true))
}

pub fn dependencies(input: &Value) -> Result<Value> {
    let mut names = HashSet::new();
    let mut deps = Vec::new();
    let mut seen = HashSet::new();
    for metadata in strings(input)? {
        let mut package = None;
        for line in metadata.lines() {
            if let Some(name) = line.strip_prefix("pkgname = ") {
                if name.is_empty() || package.replace(name).is_some() {
                    return Err("invalid package name");
                }
                names.insert(name);
            }
            if let Some(dep) = line.strip_prefix("depend = ") {
                if dep.is_empty() || dep.starts_with('-') || dep.contains(char::is_whitespace) {
                    return Err("invalid dependency");
                }
                if seen.insert(dep) {
                    deps.push(dep);
                }
            }
        }
        if package.is_none() {
            return Err("missing package name");
        }
    }
    deps.retain(|d| !names.contains(d.split(['<', '=', '>']).next().unwrap_or("")));
    Ok(json!(deps))
}

pub fn local_signatures(input: &Value) -> Result<Value> {
    let mut inserted = false;
    let mut conf = String::new();
    for line in input
        .as_str()
        .ok_or("invalid pacman configuration")?
        .lines()
    {
        if line
            .split_once('=')
            .is_some_and(|(key, _)| key.trim() == "LocalFileSigLevel")
        {
            continue;
        }
        conf.push_str(line);
        conf.push('\n');
        if line.trim() == "[options]" {
            if inserted {
                return Err("duplicate pacman options");
            }
            conf.push_str("LocalFileSigLevel = Required\n");
            inserted = true;
        }
    }
    if !inserted {
        return Err("missing pacman options");
    }
    Ok(json!(conf))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_trusted_primary_and_subkey() {
        let primary = "A".repeat(40);
        let sub = "B".repeat(40);
        let records =
            format!("pub:::::::::\nfpr:::::::::{primary}:\nsub:::::::::\nfpr:::::::::{sub}:");
        let status = format!("[GNUPG:] VALIDSIG {sub} 2026-01-01 1 0 4 0 1 10 00 {primary}");
        let mut p = json!({"fingerprint":primary,"revoked":[],"records":records,"status":status});
        assert!(certificate(&p).is_ok());
        assert!(signature(&p).is_ok());
        p["records"] = json!(format!("{records}\n{records}"));
        assert!(certificate(&p).is_err());
        p["revoked"] = json!([sub.to_lowercase()]);
        assert!(signature(&p).is_err());
        p["revoked"] = json!([]);
        for invalid in [
            String::new(),
            format!("{status}\n[GNUPG:] REVKEYSIG {sub}"),
            status.replace(&primary, &sub),
        ] {
            p["status"] = json!(invalid);
            assert!(signature(&p).is_err());
        }
    }
    #[test]
    fn require_local_signatures() {
        let r = local_signatures(&json!("[options]\n LocalFileSigLevel=Never\n[core]\n")).unwrap();
        assert_eq!(r, "[options]\nLocalFileSigLevel = Required\n[core]\n");
        assert!(local_signatures(&json!("[core]")).is_err());
    }
    #[test]
    fn exclude_embedded_dependencies() {
        let p = json!([
            "pkgname = a\ndepend = b>=1\ndepend = x>=2:1.0",
            "pkgname = b\ndepend = x>=2:1.0\ndepend = c"
        ]);
        assert_eq!(dependencies(&p).unwrap(), json!(["x>=2:1.0", "c"]));
    }
}
