//! Translate the progress line, but keep the exact backend output in the log.
use super::*;

pub(super) fn status(lang: &str, stage: Option<&str>, msg: &str) -> String {
    let (main, suffix) = msg.split_once(" · ").unwrap_or((msg, ""));
    let key = match (main, suffix) {
        ("", _) => "Готовлюсь…",
        ("Ubuntu", "Casper") => "Подготавливаю систему Ubuntu",
        ("Ubuntu", "SquashFS") => "Распаковываю систему с образа Ubuntu",
        ("Checking Arch mirrors", _) => "Проверено зеркал Arch Linux",
        ("Shrinking Windows. Keep power connected.", _) => {
            "Сжимаю раздел Windows. Не выключай компьютер."
        }
        ("Loading ISO package databases", _) => "Читаю базы пакетов ISO",
        ("Verifying package checksums", _) => "Проверяю контрольные суммы пакетов",
        ("Verifying package signatures", _) => "Проверяю подписи пакетов",
        (s, _) => s,
    };
    if cat()["strings"][key].is_object() {
        let label = tr(lang, key);
        return if suffix.is_empty() || main == "Ubuntu" {
            label.to_owned()
        } else {
            format!("{label} · {suffix}")
        };
    }
    let Some(row) = rows(&cat()["steps"])
        .iter()
        .find(|r| r[0].as_str() == stage)
    else {
        return msg.to_owned();
    };
    let title = tr(lang, s(&row[1]));
    if matches!(
        main,
        "GRUB"
            | "SDDM"
            | "FurrBoot"
            | "AUR"
            | "Snapper"
            | "GDM"
            | "Flathub"
            | "NVIDIA"
            | "TTY"
            | "APT"
            | "Ubuntu"
            | "pacstrap"
    ) {
        return format!("{title} · {msg}");
    }
    if main == "Arch Linux"
        && !suffix.is_empty()
        && (suffix.starts_with(|c: char| c.is_ascii_digit())
            || matches!(suffix, "NTP" | "SHA256 / GPG"))
    {
        return format!("{title} · {suffix}");
    }
    if lang == "ru" || lang == "en" {
        msg.to_owned()
    } else {
        title.to_owned()
    }
}

pub(super) fn advice(lang: &str, err: &str) -> Option<&'static str> {
    let key=match err {
        "missing pinned fingerprint"|"invalid signing key fingerprint"|"missing FurrOS certificate"|"missing revocation list"=>"Не удалось прочитать ключ или его отпечаток на установочном носителе. Проверь ISO и запиши его заново. Для собственной сборки нужен подписанный репозиторий FurrOS.",
        "certificate does not match pinned key"|"revoked signing key"|"invalid, expired or revoked repository signature"|"untrusted repository signature"|"no valid repository signature"|"FurrOS signature verification failed"|"missing or ambiguous FurrOS archive or signature"=>"Не удалось проверить подпись пакетов FurrOS. Проверь дату и время, сверь контрольную сумму ISO и используй образ из доверенного источника.",
        "download stopped after partitioning"=>"Загрузка прервалась после разметки. Система ещё не установлена. Проверь разделы перед повтором.",
        "download cancelled before partitioning"=>"Установка отменена до изменения разделов.",
        "estimated installation exceeds target before partitioning"=>"Недостаточно места для системы и кэша пакетов. Разметка ещё не менялась.",
        "another installation is active"=>"Установка уже запущена. Вернись в первое окно и дождись завершения.",
        "APT download failed before partitioning"=>"Не удалось скачать пакеты Ubuntu. Проверь подключение или убери дополнения. Разметка ещё не менялась.",
        "missing Ubuntu medium"|"incomplete Ubuntu image"|"cannot read Ubuntu filesystem"|"cannot unpack Ubuntu filesystem"=>"Не удалось прочитать образ Ubuntu. Проверь контрольную сумму ISO и установочный носитель.",
        "Ubuntu configuration failed"=>"Не удалось настроить Ubuntu. Сохрани журнал и проверь сообщения о пакетах и диске.",
        "Ubuntu boot configuration failed"=>"Не удалось настроить загрузку Ubuntu. Сохрани журнал и проверь EFI-раздел перед перезагрузкой.",
        "target changed or is read-only"|"target changed before partitioning"|"device gone"|"disk changed before NTFS resize"=>"Диск изменился или больше недоступен. Обнови список и заново выбери разделы.",
        "less than the selected space after alignment"=>"Границы NTFS не позволяют безопасно выделить выбранный объём. Освободи место через «Управление дисками» в Windows.",
        "NTFS shrunk but GPT update failed; inspect disk before retrying"|"GPT or Live source changed after shrinking NTFS; stop and inspect disk"|"unexpected GPT after shrinking NTFS; stop and inspect disk"=>"Проверь разметку и NTFS перед повтором. Не форматируй и не удаляй разделы.",
        "insufficient space for shrink"|"insufficient free space for selected size"|"not enough space for packages on target"=>"Для выбранных программ не хватает места. Выбери раздел побольше или убери часть программ.",
        _=>return None,
    };
    Some(tr(lang, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explains_incomplete_media_in_every_language() {
        for error in [
            "missing pinned fingerprint",
            "missing FurrOS certificate",
            "FurrOS signature verification failed",
        ] {
            let translations: std::collections::HashSet<_> = ["ru", "de", "en", "pl", "es"]
                .map(|lang| advice(lang, error).unwrap())
                .into_iter()
                .collect();
            assert_eq!(translations.len(), 5);
            assert!(translations.iter().all(|s| s.contains("ISO")));
        }
    }

    #[test]
    fn keeps_numbers_and_critical_advice_in_every_language() {
        for lang in ["ru", "de", "en", "pl", "es"] {
            let status_text = status(
                lang,
                Some("disk"),
                "Shrinking Windows. Keep power connected.",
            );
            assert_eq!(
                status_text,
                status(
                    lang,
                    Some("disk"),
                    "Сжимаю раздел Windows. Не выключай компьютер."
                )
            );
            assert!(status_text.contains("Windows"));
            assert!(
                status(lang, Some("download"), "Arch Linux · 16/54 · 7 s").ends_with("16/54 · 7 s")
            );
            assert!(status(lang, Some("packages"), "Ubuntu · SquashFS").contains("Ubuntu"));
            let mirrors = status(lang, Some("prepare"), "Checking Arch mirrors · 32");
            assert!(mirrors.ends_with(" · 32") && mirrors.contains("Arch Linux"));
            assert!(!mirrors.contains("Checking Arch mirrors"));
            assert!(status(
                lang,
                Some("download"),
                "Arch Linux · 114/334 MiB · 7/21 · 30 s"
            )
            .ends_with("114/334 MiB · 7/21 · 30 s"));
            assert!(advice(
                lang,
                "unexpected GPT after shrinking NTFS; stop and inspect disk"
            )
            .unwrap()
            .contains("NTFS"));
        }
        assert_eq!(advice("en", "unrecognized failure"), None);
    }
}
