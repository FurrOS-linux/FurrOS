//! Replay download events through the wizard without invoking an installer.
use super::*;
use std::sync::mpsc::channel;

const PROMPT: &str = r#"@@C {"action":"retry","title":"Arch Lite","detail":"Скачивание прервалось. Восстанови подключение и повтори загрузку без новой разметки."}"#;
const MIRRORS: &str = "No online FurrOS repository enabled. Check the project mirrors.";
const DRIVER: &str = "NVIDIA 580xx: cannot determine Xorg video driver ABI. Fallback: nouveau.";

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
