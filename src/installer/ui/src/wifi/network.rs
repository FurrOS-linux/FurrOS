//! NetworkManager client for the Live session. Never send credentials in argv,
//! persist a profile, or surface command output in the installation journal.
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Network {
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    pub active: bool,
}

impl Network {
    pub fn method(&self) -> Option<&'static str> {
        let security = self.security.as_str();
        if matches!(security, "--" | "") {
            Some("none")
        } else if security.contains("802.1X")
            || security.contains("EAP")
            || security.contains("WEP")
        {
            None
        } else if security.contains("WPA2") || security.split_whitespace().any(|w| w == "WPA1") {
            Some("wpa-psk")
        } else if security.contains("WPA3") {
            Some("sae")
        } else if security.contains("OWE") {
            Some("owe")
        } else {
            None
        }
    }

    pub fn needs_key(&self) -> bool {
        matches!(self.method(), Some("wpa-psk" | "sae"))
    }

    pub fn accepts(&self, key: &str) -> bool {
        if key.contains(['\n', '\r', '\0']) {
            return false;
        }
        match self.method() {
            Some("wpa-psk") => {
                (8..=63).contains(&key.len())
                    || key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
            }
            Some("sae") => (1..=63).contains(&key.len()),
            Some("none" | "owe") => key.is_empty(),
            _ => false,
        }
    }
}

fn parse(line: &str) -> Option<Network> {
    let (active, rest) = line.split_once(':')?;
    let (strength, rest) = rest.split_once(':')?;
    let (security, escaped) = rest.split_once(':')?;
    let mut name = String::new();
    let mut chars = escaped.chars();
    while let Some(c) = chars.next() {
        name.push(if c == '\\' { chars.next()? } else { c });
    }
    let signal = strength.parse::<u8>().ok()?;
    if name.is_empty() || name.len() > 32 || name.chars().any(char::is_control) || signal > 100 {
        return None;
    }
    Some(Network {
        ssid: name,
        signal,
        security: security.to_owned(),
        active: active == "*",
    })
}

fn networks(list: &str) -> Vec<Network> {
    let mut result: Vec<Network> = vec![];
    for item in list.lines().filter_map(parse) {
        if let Some(old) = result
            .iter_mut()
            .find(|n| n.ssid == item.ssid && n.security == item.security)
        {
            if (item.active, item.signal) > (old.active, old.signal) {
                *old = item;
            }
        } else {
            result.push(item);
        }
    }
    result.sort_by_key(|n| (!n.active, 100 - n.signal));
    result
}

fn nm() -> Command {
    let mut c = Command::new("/usr/bin/nmcli");
    c.env("LC_ALL", "C.UTF-8")
        .env_remove("LANGUAGE")
        .args([
            "--colors", "no", "--wait", "35", "--terse", "--escape", "yes",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

const CHECK: &str =
    "Не удалось получить список сетей. Проверь значок сети на панели и повтори поиск.";
const FAILED: &str = "Нет подключения. Проверь пароль и сигнал или выбери другую сеть.";
pub(super) const OFF: &str = "Wi-Fi выключен.";

fn query(args: &[&str]) -> Result<String, &'static str> {
    let out = nm()
        .args(args)
        .stdout(Stdio::piped())
        .output()
        .map_err(|_| CHECK)?;
    if !out.status.success() {
        return Err(CHECK);
    }
    String::from_utf8(out.stdout).map_err(|_| CHECK)
}

pub(super) fn scan(enable: bool) -> Result<Vec<Network>, &'static str> {
    if enable {
        query(&["radio", "wifi", "on"])?;
    }
    if !query(&["-f", "TYPE", "device", "status"])?
        .lines()
        .any(|t| t == "wifi")
    {
        return Err("Адаптер Wi-Fi не найден. Подключи его или используй кабель.");
    }
    if query(&["radio", "wifi"])?.trim() == "disabled" {
        return Err(OFF);
    }
    let list = |rescan: &str| -> Result<Vec<Network>, &'static str> {
        let raw = query(&[
            "-f",
            "IN-USE,SIGNAL,SECURITY,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            rescan,
        ])?;
        Ok(networks(&raw))
    };
    let mut found = list("yes")?;
    // NetworkManager can return before the first scan results reach D-Bus.
    for _ in 0..4 {
        if !found.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        found = list("no")?;
    }
    Ok(found)
}

fn activation(id: &str, with_key: bool) -> Command {
    let mut command = nm();
    command.args(["connection", "up", "uuid", id]);
    if with_key {
        command
            .args(["passwd-file", "/dev/stdin"])
            .stdin(Stdio::piped());
    }
    command
}

pub(super) fn connect(network: &Network, key: &str) -> Result<(), &'static str> {
    if !network.accepts(key) {
        return Err(FAILED);
    }
    // A private, temporary profile avoids editing or removing existing networks
    // of the same name. The kernel supplies an independent ID per attempt.
    let uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|_| FAILED)?;
    let id = uuid.trim();
    let mut add = nm();
    add.args([
        "connection",
        "add",
        "save",
        "no",
        "type",
        "wifi",
        "ifname",
        "*",
        "connection.uuid",
        id,
        "con-name",
        &network.ssid,
        "autoconnect",
        "no",
        "ssid",
        &network.ssid,
    ]);
    let method = network.method().ok_or(FAILED)?;
    if method != "none" {
        add.args(["wifi-sec.key-mgmt", method]);
    }
    if network.needs_key() {
        add.args(["wifi-sec.psk-flags", "2"]);
    }
    if !add.status().is_ok_and(|s| s.success()) {
        return Err(FAILED);
    }
    if let Ok(mut child) = activation(id, network.needs_key()).spawn() {
        if let Some(mut input) = child.stdin.take() {
            let _ = writeln!(input, "802-11-wireless-security.psk:{key}");
        }
        if child.wait().is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }
    let _ = nm().args(["connection", "delete", "uuid", id]).status();
    Err(FAILED)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_ssids_remain_exact_and_active_ap_wins() {
        let aps = networks(":82:WPA2:Клуб\\: A\\\\B \n*:27:WPA2:Клуб\\: A\\\\B \n:97::Клуб\\: A\\\\B \n:95:WPA2:\n:101::bad\n:xx::bad\n:19::Cafe\n:65::Cafe");
        assert_eq!(aps.len(), 3);
        assert!(aps[0].active);
        assert_eq!(aps[0].ssid, "Клуб: A\\B ");
        assert_eq!(aps[0].signal, 27);
        assert!(aps[0].needs_key() && !aps[1].needs_key());
        assert_eq!(aps[2].signal, 65);
    }
    #[test]
    fn never_downgrade_enterprise_or_unknown_networks() {
        for kind in ["WPA2 802.1X", "WEP", "WPA3 EAP", "unknown"] {
            assert_eq!(parse(&format!(":42:{kind}:test")).unwrap().method(), None);
        }
        assert!(parse(":32:WPA3:A").unwrap().accepts("test"));
        let psk = parse(":80:WPA2 WPA3:B").unwrap();
        assert!(!psk.accepts("1234567"));
        assert!(!psk.accepts("12345678\nnext"));
        assert!(psk.accepts("12345678"));
        assert!(psk.accepts(&"a".repeat(64)));
        assert!(!psk.accepts(&"z".repeat(64)));
        let cmd = activation("id", true);
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>().last().unwrap().to_str(),
            Some("/dev/stdin")
        );
    }
}
