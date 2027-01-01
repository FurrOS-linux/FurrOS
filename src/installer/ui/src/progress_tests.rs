//! Replay download events through the wizard without invoking an installer.
use super::*;
use std::sync::mpsc::channel;

const PROMPT: &str = r#"@@C {"action":"retry","title":"Arch Lite","detail":"Скачивание прервалось. Восстанови подключение и повтори загрузку без новой разметки."}"#;
const MIRRORS: &str = "No online FurrOS repository enabled. Check the project mirrors.";
const DRIVER: &str = "NVIDIA 580xx: cannot determine Xorg video driver ABI. Fallback: nouveau.";

#[test]
fn wifi_action_stays_visible_with_previous_disk_signatures() {
    let ctx = egui::Context::default();
    let mut wizard = Wizard::new(&ctx, true, "ru");
    wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
    wizard.page = 2;
    wizard.dry = false;
    wizard.inventory.network = false;
    wizard.inventory.disks[0]["furros_signatures"] = serde_json::json!(true);
    for lang in ["ru", "en", "de", "es", "pl"] {
        wizard.f.language(lang);
        let label = tr(lang, "Подключить Wi-Fi");
        assert!(tr(lang, wizard.navigation_tip()).contains(label));
        for size in [MIN_LAYOUT_SIZE, egui::vec2(800., 600.), egui::vec2(1280., 749.)] {
            frame(&ctx, &mut wizard, size, vec![]);
            let out = frame(&ctx, &mut wizard, size, vec![]);
            let button = locate(&out, label, size);
            assert!(button.y > locate(&out, tr(lang, "Интернет"), size).y);
            assert_eq!(out.shapes.iter().filter(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)
            }).count(), 1);
        }
    }
}

#[test]
fn routine_check_keeps_export_under_support_and_keeps_warnings_visible() {
    let size = egui::vec2(1440., 1080.);
    for lang in ["ru", "en", "de", "es", "pl"] {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut wizard = Wizard::new(&ctx, true, lang);
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 2;
        wizard.dry = false;
        wizard.inventory.disks[0]["furros_signatures"] = serde_json::json!(true);
        let labels = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().filter(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == tr(lang, text))
            }).count()
        };
        frame(&ctx, &mut wizard, size, vec![]);
        let out = frame(&ctx, &mut wizard, size, vec![]);
        let pos = locate(&out, tr(lang, "Сводка для поддержки"), size);
        assert!(pos.y > locate(&out, tr(lang, "Питание"), size).y);
        assert!(pos.y > locate(&out, tr(lang, "Проверить снова"), size).y);
        assert_eq!(labels(&out, "Сохранить сводку"), 0);
        assert_eq!(labels(&out, "Скопировать сводку"), 0);
        assert_eq!(labels(&out, "На диске найдены метки FurrOS. Они могут остаться после сбоя. Проверь содержимое диска до разметки."), 1);
        frame(&ctx, &mut wizard, size, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let click = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, &mut wizard, size, vec![click]);
        }
        frame(&ctx, &mut wizard, size, vec![]);
        let out = frame(&ctx, &mut wizard, size, vec![]);
        for key in ["Сохранить сводку", "Скопировать сводку", "Метки на разделах"] {
            assert_eq!(labels(&out, key), 1, "{lang}: {key}");
        }
        // A failed previous attempt must show the export actions even before
        // the user expands any optional information.
        wizard.inventory.recovery = "interrupted".to_owned();
        let out = frame(&ctx, &mut wizard, size, vec![]);
        assert!(locate(&out, tr(lang, "Сохранить сводку"), size).y
            < locate(&out, tr(lang, "Интернет"), size).y);
        assert_eq!(labels(&out, "Скопировать сводку"), 1);
    }
}

#[test]
fn one_click_confirms_only_the_reviewed_disk_operations() {
    let size = egui::vec2(1440., 1280.);
    for lang in messages::SUPPORTED {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, lang);
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 9;
        let f = &mut wizard.f;
        f.edition(true);
        f.disk = "/dev/vda".into();
        f.esp = "/dev/vda1".into();
        f.root = "/dev/vda3".into();
        f.ntfs = "/dev/vda2".into();
        f.give = 40;
        f.username = "tester".into();
        f.password = "test-pass".into();
        f.again = f.password.clone();
        f.accepted = true;
        for (mode, key) in [
            ("manual", "Я проверил(а) раздел и готов(а) его отформатировать"),
            ("whole", "Я понимаю, что все данные на этом диске будут удалены"),
            ("alongside", "Я сделал(а) копию важных файлов и готов(а) ставить рядом с Windows"),
        ] {
            wizard.f.mode = mode.into();
            assert!(!wizard.valid());
            frame(&ctx, &mut wizard, size, vec![]);
            let out = frame(&ctx, &mut wizard, size, vec![]);
            let pos = locate(&out, tr(lang, key), size);
            frame(&ctx, &mut wizard, size, vec![egui::Event::PointerMoved(pos)]);
            for expected in [true, false] {
                for pressed in [true, false] {
                    let click = egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    frame(&ctx, &mut wizard, size, vec![click]);
                }
                assert_eq!(wizard.valid(), expected, "{lang} {mode}");
                assert!(wizard.job.is_none());
            }
        }
    }
}

#[test]
fn saved_preflight_never_labels_the_installation_log_as_saved() {
    let ctx = egui::Context::default();
    let mut wizard = Wizard::new(&ctx, true, "ru");
    wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
    wizard.page = 2;
    wizard.f.edition(true);
    let (tx, rx) = channel();
    wizard.report = recovery::Export::Saving(rx);
    wizard.advance(&ctx);
    assert_eq!(wizard.page, 2);
    tx.send(Ok(recovery::SavedFile {
        path: "/media/demo/USB/FurrOS-summary-01.txt".into(),
        local: false,
        snapshot: "preflight".into(),
    })).unwrap();
    wizard.report.poll(&ctx);
    assert!(matches!(wizard.report, recovery::Export::Saved(_)));
    wizard.advance(&ctx);
    assert_eq!(wizard.page, 3);
    assert!(matches!(wizard.report, recovery::Export::Closed));

    // Let the journal change before the asynchronous write completes.
    wizard.page = 11;
    wizard.dry = false;
    let size = egui::vec2(1280., 920.);
    let (tx, rx) = channel();
    wizard.report = recovery::Export::Saving(rx);
    let snapshot = wizard.journal.document(
        &wizard.inventory, wizard.uefi, "", wizard.f.offline, true,
    );
    wizard.journal.record("@@S disk");
    tx.send(Ok(recovery::SavedFile {
        path: "/media/demo/USB/FurrOS-install-01.txt".into(),
        local: false,
        snapshot,
    })).unwrap();
    wizard.report.poll(&ctx);
    for lang in messages::SUPPORTED {
        wizard.f.language(lang);
        let out = frame(&ctx, &mut wizard, size, vec![]);
        locate(&out, tr(lang, "В журнале есть новые записи. Сохрани его ещё раз."), size);
        assert!(!out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == tr(lang, "Журнал сохранён"))
        }));
    }
    wizard.journal = recovery::journal::Journal::default();
    let out = frame(&ctx, &mut wizard, size, vec![]);
    locate(&out, tr(&wizard.f.lang, "Журнал сохранён"), size);
}

#[test]
fn finish_keeps_portrait_and_actions_visible_with_a_long_journal() {
    for lang in ["ru", "en", "de", "es", "pl"] {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, lang);
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 11;
        wizard.dry = false;
        wizard.f.mode = "manual".into();
        wizard.f.academy = true;
        wizard.warnings.push(MIRRORS.to_owned());
        wizard.log = (0..100).map(|i| format!("test line {i}")).collect();
        for size in [
            MIN_LAYOUT_SIZE,
            egui::vec2(800., 600.),
            egui::vec2(1024., 690.),
            egui::vec2(1280., 749.),
            egui::vec2(1920., 1080.),
        ] {
            let mut last_position = None;
            for expanded in [false, true] {
                wizard.show_log = expanded;
                wizard.report = if expanded {
                    recovery::Export::Saved(recovery::SavedFile {
                        path: "/home/demo/Desktop/FurrOS-install-01.txt".into(),
                        local: true,
                        snapshot: wizard.journal.document(
                            &wizard.inventory, wizard.uefi, &wizard.error, wizard.f.offline, true,
                        ),
                    })
                } else {
                    recovery::Export::default()
                };
                frame(&ctx, &mut wizard, size, vec![]);
                let out = frame(&ctx, &mut wizard, size, vec![]);
                let title = locate(&out, tr(lang, s(&cat()["titles"][11])), size);
                let exit = locate(&out, tr(lang, "Выйти"), size);
                let reboot = locate(&out, tr(lang, "Перезагрузить"), size);
                let save = locate(&out, tr(lang, "Сохранить журнал"), size);
                assert!(exit.x < reboot.x && reboot.y > save.y && save.y > title.y);
                let texture = wizard.textures["mascot/yuki-small.png"].id();
                let portrait = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(m) if m.texture_id == texture => {
                            let r = m.calc_bounds();
                            assert!(
                                s.clip_rect.expand(1.).contains_rect(r),
                                "{lang} {size:?} {r:?}"
                            );
                            Some(r)
                        }
                        _ => None,
                    })
                    .expect("missing Yuki");
                assert!(portrait.bottom() < save.y && portrait.left() > title.x);
                if let Some(position) = last_position {
                    assert_eq!((title, portrait, exit, reboot), position);
                }
                last_position = Some((title, portrait, exit, reboot));
            }
        }
    }
}

#[test]
fn finish_never_offers_restart_on_failure_or_preview() {
    let ctx = egui::Context::default();
    let mut wizard = Wizard::new(&ctx, true, "ru");
    wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
    wizard.page = 11;
    for (dry, error) in [(true, ""), (true, "disk"), (false, "disk")] {
        wizard.dry = dry;
        wizard.error = error.to_owned();
        let out = frame(&ctx, &mut wizard, MIN_LAYOUT_SIZE, vec![]);
        locate(&out, "Выйти", MIN_LAYOUT_SIZE);
        assert!(!out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Перезагрузить")
        }));
        if !error.is_empty() {
            locate(&out, "Установка остановлена", MIN_LAYOUT_SIZE);
        }
    }
}

#[test]
fn finish_does_not_close_during_a_log_write() {
    let ctx = egui::Context::default();
    let mut wizard = Wizard::new(&ctx, true, "ru");
    wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
    wizard.page = 11;
    wizard.dry = false;
    let (_tx, rx) = channel();
    wizard.report = recovery::Export::Saving(rx);
    for busy in [true, false] {
        if !busy {
            wizard.report = recovery::Export::default();
        }
        let out = frame(&ctx, &mut wizard, MIN_LAYOUT_SIZE, vec![]);
        let pos = locate(&out, "Выйти", MIN_LAYOUT_SIZE);
        frame(
            &ctx,
            &mut wizard,
            MIN_LAYOUT_SIZE,
            vec![egui::Event::PointerMoved(pos)],
        );
        for pressed in [true, false] {
            let click = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let out = frame(&ctx, &mut wizard, MIN_LAYOUT_SIZE, vec![click]);
            let closed = out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::Close));
            assert_eq!(closed, !busy && !pressed);
        }
    }
}

fn frame(
    ctx: &egui::Context,
    wizard: &mut Wizard,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| wizard.shell(ctx))
}

fn locate(out: &egui::FullOutput, text: &str, size: egui::Vec2) -> egui::Pos2 {
    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    for clipped in &out.shapes {
        if let egui::Shape::Text(t) = &clipped.shape {
            if t.galley.text() == text {
                let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                assert!(
                    clipped
                        .clip_rect
                        .intersect(viewport)
                        .expand(1.)
                        .contains_rect(r),
                    "{text} clipped at {size:?}: {r:?}"
                );
                return r.center();
            }
        }
    }
    panic!("missing {text} at {size:?}");
}

#[test]
fn retry_prompt_stays_usable_after_repeated_network_loss() {
    for lang in ["ru", "en", "de", "es", "pl"] {
        for size in [
            MIN_LAYOUT_SIZE,
            egui::vec2(800., 600.),
            egui::vec2(1180., 780.),
        ] {
            let ctx = egui::Context::default();
            let mut w = Wizard::new(&ctx, true, lang);
            w.inventory = w.scan.take().unwrap().recv().unwrap();
            w.f.edition(false);
            // Show the real network control for layout and pointer checks.
            // No installer is launched and no live scan is requested.
            w.dry = false;
            w.page = 10;
            let (send, events) = channel();
            let (reply, answers) = channel();
            w.job = Some(Job { events, reply });
            let push = |line: &str| send.send(Event::Line(line.into())).unwrap();
            push("@@S download");
            push("@@P 40.0 Arch Linux · verified package availability");
            w.poll(&ctx);
            let first = frame(&ctx, &mut w, size, vec![]);
            locate(
                &first,
                tr(
                    lang,
                    "Пакеты доступны на зеркалах. Загрузка ещё не началась.",
                ),
                size,
            );
            push(&format!("@@W {DRIVER}"));
            push(&format!("@@W {MIRRORS}"));
            push("@@P 49.5 Arch Linux · 250/500 MiB · 4/8 · 8 s");
            for cycle in 0..3 {
                for attempt in ["2/3", "3/3"] {
                    push(&format!("@@W Arch Linux · retry {attempt}"));
                    w.poll(&ctx);
                    assert_eq!(w.warnings, [DRIVER, MIRRORS]);
                    let out = frame(&ctx, &mut w, size, vec![]);
                    let label = format!("{} · {attempt}", tr(lang, "Повторяю загрузку"));
                    locate(&out, &label, size);
                }
                push(PROMPT);
                w.poll(&ctx);
                let out = frame(&ctx, &mut w, size, vec![]);
                locate(&out, tr(lang, "Прервать установку"), size);
                let paused = tr(lang, "Загрузка приостановлена");
                locate(&out, paused, size);
                locate(&out, tr(lang, "Подключить Wi-Fi"), size);
                locate(&out, tr(lang, "Чтобы продолжить, выбери действие."), size);
                if lang != "ru" {
                    assert_ne!(paused, "Загрузка приостановлена");
                }
                let pos = locate(&out, tr(lang, "Повторить загрузку"), size);
                frame(&ctx, &mut w, size, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    let click = egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    frame(&ctx, &mut w, size, vec![click]);
                }
                assert_eq!(answers.try_recv(), Ok(true), "{lang} {size:?} {cycle}");
                assert!(w.question.is_none());
                let resumed = tr(lang, "Возобновляю загрузку…");
                if lang != "ru" {
                    assert_ne!(resumed, "Возобновляю загрузку…");
                }
                let out = frame(&ctx, &mut w, size, vec![]);
                locate(&out, resumed, size);
            }
            push("@@P 54 Arch Linux · SHA256 / GPG");
            w.poll(&ctx);
            assert_eq!(w.status, "Arch Linux · SHA256 / GPG");
            assert_eq!(w.warnings, [DRIVER, MIRRORS]);
            assert_eq!(
                w.log
                    .iter()
                    .filter(|x| x.starts_with("@@W Arch Linux · retry "))
                    .count(),
                6
            );
            assert_eq!(w.log.iter().filter(|x| *x == PROMPT).count(), 3);
            w.dry = true;
            send.send(Event::Done(Ok(()))).unwrap();
            w.poll(&ctx);
            assert_eq!(w.page, 11);
            assert!(w.error.is_empty() && w.question.is_none());
            assert_eq!(w.warnings, [DRIVER, MIRRORS]);
        }
    }
}

#[test]
fn lost_partial_archive_updates_counts_without_rewinding_installation() {
    let ctx = egui::Context::default();
    let mut w = Wizard::new(&ctx, true, "en");
    let (send, events) = channel();
    w.job = Some(Job {
        events,
        reply: channel().0,
    });
    for line in [
        "@@S download",
        "@@P 49.5 Arch Linux · 250/500 MiB · 4/8 · 8 s",
        "@@W Arch Linux · retry 2/3",
        "@@P 48.6 Arch Linux · 200/500 MiB · 3/8 · 14 s",
        "@@P 49.0 Arch Linux · 222/500 MiB · 3/8 · 16 s",
        "@@P 38.0 stale",
        "@@P 38.0 Arch Linux · 520/500 MiB · 4/8 · 17 s",
        "@@P NaN Arch Linux · 2/500 MiB · 1/8 · 18 s",
        "@@P -2 Arch Linux · 23/500 MiB · 1/8 · 19 s",
        "@@P 3.0 Arch Linux · 20/500 MiB · 15/8 · 20 s",
    ] {
        send.send(Event::Line(line.into())).unwrap();
    }
    w.poll(&ctx);
    assert_eq!(w.progress, 0.495);
    assert_eq!(w.status, "Arch Linux · 222/500 MiB · 3/8 · 16 s");
    assert!(w.warnings.is_empty());
}
