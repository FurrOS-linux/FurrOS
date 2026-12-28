//! Validate the original request before any privileged installation step.
use super::{json, plan, system, Result, Value};
use std::path::Path;
use std::sync::LazyLock;
pub(super) static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../ui/resources/catalog.json"))
        .expect("installer catalog")
});
pub fn normalize(p: &mut Value, dry: bool) -> Result<Value> {
    let checked = check(p, dry)?;
    p["kernel"] = checked["kernel"].clone();
    Ok(checked)
}
#[test]
fn legacy_kernel_is_normalized_before_install() {
    let mut p = json!({"username":"tester","password":"test-value","desktop":"xfce","disk":"/dev/vda","mode":"whole","offline":true,"kernel":"linux-furros"});
    normalize(&mut p, true).unwrap();
    assert_eq!(p["kernel"], "linux");
    let mut kernels = crate::strings(&CATALOG["policy"]["kernels"]).unwrap();
    kernels.sort();
    let mut supported = super::kernels::ALL;
    supported.sort();
    assert_eq!(kernels, supported);
    for kernel in kernels {
        p["kernel"] = json!(kernel);
        normalize(&mut p, true).unwrap();
        assert_eq!(p["kernel"], kernel);
    }
    p["kernel"] = json!("linux-other");
    assert!(normalize(&mut p, true).is_err());
}
pub fn check(p: &Value, dry: bool) -> Result<Value> {
    let obj = p.as_object().ok_or("expected installation plan")?;
    if obj.keys().any(|k| k.starts_with('_')) {
        return Err("reserved installation field");
    }
    let uefi = dry || Path::new("/sys/firmware/efi").is_dir();
    let protected = if dry {
        None
    } else {
        super::keep_windows::detect()?
    };
    let mut policy = CATALOG["policy"].clone();
    if let Some(desktop) = p["desktop"]
        .as_str()
        .filter(|d| super::ubuntu::offline_desktop(d))
    {
        policy["offline_desktop"] = json!(desktop);
    }
    let checked =
        plan::validate(&json!({"plan":p,"catalog":policy,"uefi":uefi,"keep_windows":protected}))?;
    system::account(
        &json!({"username":p["username"],"fullname":p.get("fullname").unwrap_or(&p["username"]),"lock_root":p.get("lock_root").unwrap_or(&Value::Bool(true))}),
    )?;
    super::users::password(&p["password"])?;
    if p["encrypt"] == true {
        let pass = p["encrypt_password"]
            .as_str()
            .ok_or("missing encryption password")?;
        if pass.len() < 6 || !pass.bytes().all(|b| (32..=126).contains(&b)) {
            return Err("invalid encryption password");
        }
    }
    if let Some(toggle) = p.get("layout_toggle") {
        if !CATALOG["toggles"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|x| x[0] == *toggle))
        {
            return Err("unknown keyboard shortcut");
        }
    }
    for k in ["wallpaper", "wallpaper_video", "locale"] {
        if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
            let s = v.as_str().ok_or("expected text option")?;
            if matches!(s, "." | "..")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.@-".contains(&b))
            {
                return Err("invalid option name");
            }
        }
    }
    if let Some(h) = p.get("hostname") {
        let name = h.as_str().ok_or("invalid hostname")?;
        if name.is_empty()
            || name.len() > 63
            || name.starts_with('-')
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("invalid hostname");
        }
    }
    if let Some(z) = p.get("timezone") {
        let zone = z.as_str().ok_or("invalid time zone")?;
        if zone.split('/').any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        }) || (!dry && !Path::new("/usr/share/zoneinfo").join(zone).is_file())
        {
            return Err("invalid time zone");
        }
    }
    Ok(checked)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"username":"tester","password":"test-only","desktop":"xfce","disk":"/dev/vda","mode":"whole","offline":true,"timezone":"Asia/Yekaterinburg","layout_toggle":"grp:alt_shift_toggle"})
    }
    #[test]
    fn no_secrets_in_result() {
        let result = check(&sample(), true).unwrap();
        assert_eq!(result, json!({"kernel":"linux","targets":["/dev/vda"]}));
    }
    #[test]
    fn rejects_injected_state_and_invalid_paths() {
        for (k, v) in [
            ("_work", "/tmp"),
            ("username", "root"),
            ("timezone", "../UTC"),
            ("hostname", "--all"),
            ("password", "abcd\n1234"),
            ("layout_toggle", "x"),
            ("wallpaper", "../x"),
            ("disk", "/dev/../etc"),
        ] {
            let mut p = sample();
            p[k] = json!(v);
            assert!(check(&p, true).is_err(), "{k}")
        }
    }
    #[test]
    fn account_password_requires_four_characters() {
        let mut p = sample();
        p["password"] = json!("кот");
        assert!(check(&p, true).is_err());
        p["password"] = json!("котя");
        assert!(check(&p, true).is_ok());
    }
    #[test]
    fn encryption_requires_printable_passphrase() {
        let mut p = sample();
        p["encrypt"] = json!(true);
        assert!(check(&p, true).is_err());
        p["encrypt_password"] = json!("тест1234");
        assert!(check(&p, true).is_err());
        p["encrypt_password"] = json!("12345");
        assert!(check(&p, true).is_err());
        p["encrypt_password"] = json!("123456");
        assert!(check(&p, true).is_ok());
    }
}
