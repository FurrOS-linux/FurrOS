#pragma once

// Debug-only exercise of the real widgets. Only the local ISO check uses
// the real transfer controller. It stops before USB selection.
namespace view {
class Scenario final {
    Window &w;
    QDir out;
    QString lang;
    QJsonArray rows;

    static void expect(bool result, const char *detail) {
        if (!result)
            throw std::runtime_error(detail);
    }

    static void wait(int ms = 60) {
        QEventLoop loop;
        QTimer::singleShot(ms, &loop, &QEventLoop::quit);
        loop.exec();
    }

    template <typename Check> static void until(Check done, const char *detail) {
        for (int i = 0; i < 80 && !done(); ++i)
            wait(25);
        expect(done(), detail);
        wait(30);
    }

    static void key(QWidget *target, int symbol) {
        target->setFocus();
        for (auto kind : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent e(kind, symbol, Qt::NoModifier);
            QApplication::sendEvent(target, &e);
        }
    }

    QPushButton *buttonFor(const QString &key) {
        auto name = w.t(key);
        for (auto b : w.pages.value(w.currentPage)->findChildren<QPushButton *>())
            if (b->isVisible() && b->text() == name)
                return b;
        throw std::runtime_error(("Missing button " + key).toStdString());
    }

    void repairAccess() {
        auto button = w.setup->findChild<QPushButton *>("checkFurrBoot");
        auto other = w.error->findChild<QPushButton *>("checkFurrBoot");
        expect(button && other && !button->isVisible(), "Unexpected repair action in demo");
        w.options["windows"] = true;
        w.options["demo"] = false;
        w.setup->compatibility->show();
        w.setup->failed(w.t("error"));
        button->parentWidget()->show();
        w.fit();
        wait(50);
        auto frame = w.frames.value("setup");
        frame->reset();
        wait(50);
        auto retry = w.setup->retry;
        expect(retry->isVisible() && w.rect().contains(QRect(retry->mapTo(&w, QPoint()), retry->size())),
               "No retry option for an unavailable release");
        expect(!w.setup->go->isVisible(), "Download still offered after lookup failure");
        capture("setup", "repair-offline");
        frame->ensureWidgetVisible(button);
        wait(30);
        expect(button->isVisible() && button->isEnabled() && !button->text().isEmpty(),
               "No offline access to FurrBoot check");
        const auto bounds = QRect(button->mapTo(&w, QPoint()), button->size());
        expect(w.rect().contains(bounds), "Repair button outside setup");
        bool seen = false;
        QTimer::singleShot(65, &w, [&] {
            if (auto m = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
                seen = m->defaultButton() == m->button(QMessageBox::No) &&
                       m->text() == repairText(w.flow, "check") &&
                       m->button(QMessageBox::Yes)->text() == w.t("yes") &&
                       m->button(QMessageBox::No)->text() == w.t("no");
                m->grab().save(out.filePath(lang + "-repair-confirm.png"));
                m->reject();
            }
        });
        key(button, Qt::Key_Space);
        expect(seen && !w.flow.repairBusy && w.isEnabled(), "Repair confirmation did not cancel");
        for (int code : {10, 1223}) {
            w.flow.repairBusy = true;
            w.setEnabled(false);
            w.handle({{"event", "repair"}, {"code", code}});
            expect(!w.flow.repairBusy && w.isEnabled(), "Cancellation failed to unblock the window");
        }
        seen = false;
        QTimer::singleShot(65, &w, [&] {
            if (auto m = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
                seen = m->text() == repairText(w.flow, "14") && m->text() != repairText(w.flow, "0") &&
                       m->button(QMessageBox::Ok)->text() == w.t("close");
                m->grab().save(out.filePath(lang + "-repair-verify.png"));
                m->accept();
            }
        });
        w.flow.repairBusy = true;
        w.handle({{"event", "repair"}, {"code", 14}});
        expect(seen && !w.flow.repairBusy && w.isEnabled(), "Wrong verification warning");
        key(retry, Qt::Key_Space);
        until([&] { return !retry->isVisible() && w.setup->go->isEnabled(); }, "Retry did not restore setup");
        expect(w.setup->go->isVisible() && w.setup->folder->isVisible(),
               "Missing download controls after retry");
        other->parentWidget()->show();
        w.display("error");
        w.fit();
        expect(other->isVisible(), "Missing recovery in download error page");
        capture("error", "repair-error");
    }

    void updatePrompt() {
        w.display("setup");
        wait();
        auto setup = w.setup;
        expect(setup->update->isHidden(), "Demo or preview offered updates");
        setup->update->show();
        w.fit();
        wait(40);
        setup->silent = true;
        w.handle({{"event", "error"}, {"task", "check_update"}});
        expect(!setup->silent && setup->update->isEnabled(), "Silent check blocked the downloader");
        bool seen = false;
        QTimer::singleShot(65, &w, [&] {
            if (auto m = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
                seen = m->defaultButton() == m->button(QMessageBox::No) &&
                       m->text() == w.t("update_ask", "1.10.0");
                m->grab().save(out.filePath(lang + "-update.png"));
                key(m, Qt::Key_Escape);
            }
        });
        w.handle({{"event", "updates"}, {"version", "1.10.0"}});
        expect(seen && !w.flow.updateBusy && w.isEnabled(), "Update confirmation did not cancel");
        setup->update->hide();
    }

    void compatibilityReport() {
        auto setup = w.setup;
        expect(setup->compatibility->isHidden(), "Demo should not offer native probing");
        setup->compatibility->show();
        w.fit();
        wait(50);
        auto button = setup->compatibility;
        auto frame = w.frames.value("setup");
        frame->ensureWidgetVisible(button);
        expect(button->isVisible() &&
                   button->mapTo(w.currentPage == "setup" ? setup : nullptr, QPoint()).x() +
                           button->width() <=
                       setup->width(),
               "Windows compatibility access outside setup");
        key(button, Qt::Key_Space);
        auto d = setup->conditions.data();
        expect(d && d->isVisible() && d->running, "Compatibility probe did not start");
        d->updateSize(1024);
        auto ready = [&] {
            until([&] { return setup->conditions && !d->running; }, "Compatibility probe timed out");
        };
        ready();
        expect(!d->running && d->retry->isEnabled() && d->checkedSize == 1024,
               "Delayed build size was ignored");
        expect(d->summary->text() == d->t("supported"), "Expected supported model");
        expect(d->detail->toPlainText().contains("#2 C:"), "Windows partition details missing");
        auto shot = [&](QString scene) {
            auto available = d->screen()->availableGeometry().size();
            auto frame = d->frameGeometry().size();
            expect(frame.width() <= available.width() && frame.height() <= available.height(),
                   "Compatibility report outside screen");
            expect(d->detail->height() > 65, "No room for details");
            expect(d->grab().save(out.filePath(lang + "-" + scene + ".png")), "Could not save report");
        };
        shot("compatible");
        d->updateSize(80LL * 1024 * 1024 * 1024);
        ready();
        expect(!d->running && d->summary->text() == d->t("blocked"), "Image too big should fail");
        expect(d->detail->toPlainText().section('\n', 1, 1).contains(" · " + d->t("fail")),
               "Cause hidden below passing checks");
        shot("blocked");
        d->updateSize(0);
        ready();
        expect(!d->running && d->summary->text() == d->t("unfinished"), "Missing disk read failed open");
        expect(d->boundary->text().contains(d->t("access_denied")), "Missing access denied message");
        expect(!d->detail->horizontalScrollBar()->isVisible(), "Horizontal scrolling required");
        shot("denied");
        setup->showConditions();
        expect(setup->conditions == d, "Opened a second window");
        ready();
        key(d->retry, Qt::Key_Space);
        key(d, Qt::Key_Escape);
        expect(!d->isVisible(), "Escape blocked on disk query");
        setup->showConditions();
        expect(setup->conditions == d && d->isVisible(), "Did not reuse pending check");
        ready();
        expect(d->checkedSize == w.flow.edition["size"].toInteger(), "Obsolete conditions on reopen");
        key(d->retry, Qt::Key_Space);
        key(d, Qt::Key_Escape);
        until([&] { return !setup->conditions; }, "Close pending compatibility window");
        button->hide();
    }

    void bootInstructions() {
        w.options["windows"] = true;
        w.flow.written = true;
        w.display("done");
        wait();
        key(buttonFor("boot_guide"), Qt::Key_Space);
        wait(190);
        auto dialog = w.done->dialog.data();
        expect(dialog && dialog->isVisible(), "Missing boot instructions");
        until([&] { return !dialog->loading; }, "Boot guide timed out");
        expect(!dialog->loading && dialog->save->isEnabled() && !dialog->next->isEnabled(),
               "Read before power options");
        expect(dialog->guide->toPlainText().contains("Lenovo · ThinkPad"), "Boot device detection");
        expect(dialog->links.size() == 3, "Missing manual links");
        auto shot = [&](QString scene) {
            auto available = dialog->screen()->availableGeometry().size();
            auto frame = dialog->frameGeometry().size();
            expect(frame.width() <= available.width() && frame.height() <= available.height(),
                   "Boot guide outside screen");
            for (auto b : dialog->findChildren<QAbstractButton *>()) {
                if (b->isVisible())
                    expect(b->mapTo(dialog, QPoint(0, 0)).x() + b->width() <= dialog->width(),
                           "Clipped boot button");
            }
            expect(dialog->grab().save(out.filePath(lang + "-" + scene + ".png")), "Could not save guide");
        };
        shot("guide");
        auto path = out.filePath(lang + "-boot.txt");
        expect(dialog->writeText(path), "Cannot write guide");
        QFile f(path);
        expect(f.open(QIODevice::ReadOnly) && f.readAll().contains("https://support.microsoft.com/"),
               "Lost recovery link");
        key(dialog->read, Qt::Key_Space);
        expect(dialog->next->isEnabled(), "No Continue after reading");
        key(dialog->next, Qt::Key_Space);
        wait();
        expect(dialog->pages->currentIndex() == 1, "Missing power screen");
        for (auto b : dialog->actions)
            expect(b->isVisible() && !b->isEnabled(), "Demo must never run power actions");
        shot("actions");
        key(dialog->back, Qt::Key_Space);
        wait();
        expect(dialog->pages->currentIndex() == 0, "Back from power screen");
        key(dialog, Qt::Key_Escape);
        wait();
        expect(!w.done->dialog.data(), "Boot guide did not close");
        w.flow.written = false;
    }

    void capture(const QString &page, QString name = {}) {
        expect(w.currentPage == page, "Unexpected page");
        wait(45);
        auto p = w.pages[page];
        auto f = w.frames[page];
        for (auto a : p->findChildren<QAbstractAnimation *>())
            if (a->duration() == 380 || a->duration() == 400)
                a->setCurrentTime(a->duration());
        wait(40);
        QJsonArray controls;
        for (auto c : p->findChildren<QWidget *>()) {
            if (!c->isVisible())
                continue;
            QString value;
            if (auto b = qobject_cast<QAbstractButton *>(c))
                value = b->text();
            else if (auto l = qobject_cast<QLabel *>(c))
                value = l->text();
            else if (auto line = qobject_cast<QLineEdit *>(c))
                value = line->text();
            else if (auto combo = qobject_cast<QComboBox *>(c))
                value = combo->currentText();
            else
                continue;
            auto origin = c->mapTo(&w, QPoint(0, 0));
            controls.append(QJsonArray{c->metaObject()->className(), c->objectName(),
                                       QJsonArray{origin.x(), origin.y(), c->width(), c->height()},
                                       value.left(90)});
        }
        auto fw = w.frameGeometry(), area = w.screen()->availableGeometry();
        if (name.isEmpty())
            name = page;
        rows.append(QJsonObject{
            {"page", page},
            {"lang", lang},
            {"scene", name},
            {"controls", controls},
            {"window", QJsonArray{fw.width(), fw.height()}},
            {"work", QJsonArray{area.width(), area.height()}},
            {"scroll", QJsonArray{f->horizontalScrollBar()->maximum(), f->verticalScrollBar()->maximum()}},
            {"outside", !area.contains(fw)}});
        expect(w.grab().save(out.filePath(lang + "-" + name + ".png")), "Could not save screenshot");
    }

    void liveScreens() {
        auto install = w.done->live;
        expect(install->isHidden(), "No Live offer before verification");
        w.options["windows"] = true;
        w.options["live_capable"] = true;
        w.done->offer();
        expect(w.done->checking->isVisible() && !install->isEnabled(), "Missing Live scan progress");
        capture("done", "live-check");
        w.handle({{"event", "live_offer"}});
        expect(install->isVisible() && w.done->checking->isHidden(), "Missing Live option");
        capture("done", "live-offer");
        key(install, Qt::Key_Space);
        auto p = w.live;
        expect(w.currentPage == "live" && !p->consent->isVisible() && p->go->isEnabled(),
               "Missing Live entry");
        capture("live");
        // Exercise the real rejection in the demo controller before delivering
        // synthetic worker results to the UI. No system worker runs in QA.
        key(p->go, Qt::Key_Space);
        expect(!p->running && p->bar->isHidden() && p->conditions->isVisible(), "Demo issued a boot command");
        auto reply = [&](QString result, bool ready = false) {
            p->running = true;
            w.handle({{"event", "live"}, {"state", result}, {"can_restart", ready}});
        };
        auto phase = [&](QString stage, qint64 done = 0, qint64 total = 0) {
            w.handle({{"event", "live_progress"}, {"stage", stage}, {"done", done}, {"total", total}});
            expect(p->running && p->ticker.isActive() && p->bar->isVisible() && !p->go->isEnabled() &&
                       !p->back->isEnabled() && p->phase->text() == w.flow.liveMessage(stage) &&
                       p->phase->text() != stage,
                   "Missing, untranslated or unlocked Live progress");
        };
        auto originalSize = w.size();
        auto frame = w.frames.value("live");
        auto progressInView = [&] {
            wait(70);
            auto viewport = frame->viewport();
            expect(viewport->rect().contains(QRect(p->bar->mapTo(viewport, QPoint()), p->bar->size())),
                   "Live progress is outside the viewport after clicking the bottom action");
        };
        w.resize(540, 380);
        wait(80);
        frame->ensureWidgetVisible(p->go);
        wait(60);
        p->begin();
        phase("working");
        progressInView();
        expect(p->detail->text().startsWith(w.flow.liveMessage("elapsed").section('%', 0, 0)) &&
                   !p->detail->text().contains("%1"),
               "Missing elapsed time");
        w.resize(originalSize);
        wait(80);
        for (auto key : {"confirm", "check_system", "check_source", "check_existing"})
            phase(key);
        phase("copy_image", 2880LL << 20, 4608LL << 20);
        expect(p->detail->text().startsWith("62%"), "Wrong byte count during Live copy");
        wait(450);
        capture("live", "live-copy");
        for (auto key : {"flush_image", "write_loader", "verify_image", "recheck_system", "check_backup"})
            phase(key);
        expect(!p->detail->text().contains('%'), "Unknown-length phase retained a percentage");
        reply("ready", true);
        expect(p->consent->isVisible() && !p->go->isEnabled(), "Restart did not require consent");
        expect(p->bar->isVisible() && p->phase->text().contains("100%") && !p->ticker.isActive(),
               "Prepared Live never completed");
        w.handle({{"event", "live_progress"}, {"stage", "rollback"}});
        expect(p->phase->text().contains("100%"), "Late event replaced the preparation result");
        wait(500);
        capture("live", "live-ready");
        key(p->consent, Qt::Key_Space);
        expect(p->go->isEnabled(), "Restart confirmation missing");
        w.resize(540, 380);
        wait(80);
        frame->ensureWidgetVisible(p->go);
        p->begin();
        phase("verify_image", 3LL << 30, 4LL << 30);
        progressInView();
        w.resize(originalSize);
        expect(p->detail->text().startsWith("75%"), "Missing second Live verification");
        wait(450);
        capture("live", "live-recheck");
        reply("cancelled", true);
        expect(!p->go->isEnabled() && !p->consent->isChecked(), "Reused consent after cancellation");
        expect(!p->ticker.isActive() && p->bar->isHidden(), "Cancelled Live looks busy");
        key(p->consent, Qt::Key_Space);
        p->begin();
        phase("schedule");
        capture("live", "live-schedule");
        reply("restarting");
        expect(p->bar->isVisible() && p->ticker.isActive() && p->go->isHidden() && !p->back->isEnabled(),
               "One-time restart lost progress");
        capture("live", "live-restarting");
        p->begin();
        phase("rollback");
        reply("recovery");
        expect(p->go->isHidden() && p->status->isVisible() && p->bar->isHidden() && !p->ticker.isActive(),
               "Unconfirmed recovery permits restart");
        capture("live", "live-recovery");
        key(p->back, Qt::Key_Space);
        expect(w.currentPage == "done" && install->isHidden() && w.done->checking->isHidden(),
               "Unsafe retry after unconfirmed recovery");
        w.options["live_capable"] = false;
    }

    void closeWindow() {
        // Keep the scenario loop alive long enough to check actual visibility.
        qApp->setQuitOnLastWindowClosed(false);
        w.flow.repairBusy = true;
        expect(!w.close() && w.isVisible() && !w.closing, "Close during repair");
        w.flow.repairBusy = false;
        w.flow.updateBusy = true;
        expect(!w.close() && w.isVisible() && !w.closing, "Close during update");
        w.flow.updateBusy = false;
        if (w.currentPage == "done")
            key(buttonFor("close"), Qt::Key_Space);
        else
            w.close();
        until([&] { return !w.isVisible(); }, "Close left a disabled window");
        expect(w.closeReady && !w.poll.isActive(), "Closed before workers stopped");
    }

    void kit() {
        expect(!w.options["media_dir"].toString().isEmpty(), "Missing ISO directory");
        for (auto b : w.pages["lang"]->findChildren<QPushButton *>()) {
            if (b->property("language").toString() == lang) {
                key(b, Qt::Key_Space);
                break;
            }
        }
        key(w.pages["intro"], Qt::Key_Escape);
        until([&] { return w.currentPage == "setup" && w.setup->go->isEnabled()
                          && w.flow.edition.contains("offline"); }, "Local edition was not selected");
        const bool full = w.flow.edition["offline"].toBool();
        expect(w.flow.edition["name"].toString().startsWith(full ? "furros-offline-" : "furros-1."),
               "Wrong local ISO edition");
        expect(w.setup->hint->isVisible() && w.setup->hint->text() == w.t(full ? "offline_only" : "lite"),
               "Missing installation network requirement");
        expect(w.setup->go->text() == w.t("verify_kit") && w.setup->update->isHidden(), "Online controls visible");
        const auto image = QDir(w.setup->folder->text()).filePath(w.flow.edition["name"].toString());
        expect(QFileInfo(image).isFile(), "Missing paired ISO");
        capture("setup");
        key(w.setup->go, Qt::Key_Space);
        expect(w.currentPage == "download", "Not verifying");
        wait(180);
        if (w.currentPage == "download")
            capture("download");
        for (int i = 0; i < 3000 && w.currentPage == "download"; ++i)
            wait(50);
        expect(w.currentPage == "done" && w.flow.verified(), "ISO did not pass validation");
        expect(buttonFor("usb") && buttonFor("usb")->isEnabled(), "No USB action");
        if (w.options["full_kit"].toBool()) {
            expect(w.setup->offline->isChecked() == full, "Wrong selected kit edition");
            expect(!w.setup->compatibility->isHidden(), "Missing Windows compatibility check");
            expect(!w.done->live->isHidden(), "No Live status after ISO verification");
            capture("done", "live-check");
            // Wait for the real, read-only host assessment. Never authorize
            // staging, device writes or a restart in this scenario.
            for (int i = 0; i < 1400 && w.flow.liveState.isEmpty(); ++i)
                wait(50);
            expect(w.flow.liveState == "offered" || w.flow.liveState == "unavailable",
                   "No verdict on Live boot");
            expect(w.done->live->isEnabled(), "No way to check why Live is unavailable");
            expect(w.done->live->text() == w.flow.liveMessage(w.flow.canLive() ? "offer" : "why"),
                   "Live button does not reflect the assessment");
            capture("done");
            if (w.flow.canLive()) {
                key(w.done->live, Qt::Key_Space);
                expect(w.currentPage == "live" && w.live->go->isEnabled(), "Missing Live preparation");
                capture("live");
            }
        } else {
            capture("done");
        }
    }

    void pages() {
        capture("lang");
        for (auto b : w.pages["lang"]->findChildren<QPushButton *>()) {
            if (b->property("language").toString() == lang) {
                key(b, Qt::Key_Space);
                break;
            }
        }
        expect(w.currentPage == "intro", "Language keyboard activation");
        key(w.pages["intro"], Qt::Key_Escape);
        capture("setup");
        key(buttonFor("download"), Qt::Key_Space);
        expect(w.currentPage == "download", "Download did not start");
        wait(160);
        key(buttonFor("pause"), Qt::Key_Space);
        for (int i = 0; i < 30 && w.currentPage == "download"; ++i)
            wait(50);
        expect(w.currentPage == "setup", "Cancellation did not return to setup");
        constexpr auto bytes = 2718859264LL;
        w.display("download");
        w.download->progress(
            {{"stage", "download"}, {"done", qint64(bytes * .73)}, {"total", bytes}, {"speed", 8388608}});
        capture("download");
        w.download->progress({{"stage", "join"}, {"done", bytes / 2}, {"total", bytes}, {"speed", 0}});
        capture("download", "join");
        w.flow.image = {{"path", "FurrOS-1.0-x86_64.iso"}, {"verified", true}, {"sha256", QString(64, 'a')}};
        w.options["demo"] = false;
        w.options["usb"] = true;
        w.display("done");
        capture("done");
        liveScreens();
        key(buttonFor("usb"), Qt::Key_Space);
        expect(w.currentPage == "usb", "Expected USB page");
        QJsonObject drive{
            {"model", "SD 64"}, {"path", "/dev/sdx"}, {"size", 64LL * 1024 * 1024 * 1024}, {"sector", 512}};
        auto disks = [&](QJsonArray rows) {
            w.usb->scanned({{"event", "disks"}, {"serial", 13}, {"devices", rows}});
            wait();
        };
        auto refresh = buttonFor("refresh");
        key(refresh, Qt::Key_Space);
        disks({drive});
        capture("usb");
        auto checkbox = w.usb->findChild<QCheckBox *>();
        auto go = buttonFor("write");
        expect(checkbox && !checkbox->isEnabled() && !go->isEnabled(), "USB requires a choice");
        auto pick = [&](QString path) {
            for (auto b : w.usb->findChildren<QPushButton *>())
                if (b->isVisible() && b->accessibleName().contains(path)) {
                    key(b, Qt::Key_Space);
                    return;
                }
            throw std::runtime_error("Missing USB row");
        };
        pick("sdx");
        expect(checkbox->isEnabled() && !go->isEnabled(), "USB requires explicit confirmation");
        key(checkbox, Qt::Key_Space);
        expect(go->isEnabled(), "Confirm a compatible USB stick");
        key(refresh, Qt::Key_Space);
        expect(!go->isEnabled() && !checkbox->isChecked(), "Revoke consent on rescan");
        auto four = drive, small = drive;
        four["path"] = "/dev/sdy";
        four["sector"] = 4096;
        small["path"] = "/dev/sdz";
        small["size"] = 512;
        disks({drive, four, small});
        pick("sdx");
        key(checkbox, Qt::Key_Space);
        pick("sdy");
        expect(!checkbox->isEnabled() && !checkbox->isChecked() && !go->isEnabled(),
               "Require 512-byte logical sectors");
        capture("usb", "4kn");
        pick("sdz");
        expect(!checkbox->isEnabled() && !go->isEnabled(), "Refuse small device");
        w.options["demo"] = true;
        bootInstructions();
        w.error->error(
            {{"message", lang == "ru" ? "Проверь подключение" : "Check network"}, {"task", "download"}});
        w.display("error");
        capture("error");
        key(buttonFor("retry"), Qt::Key_Space);
        expect(w.currentPage == "setup", "Retry must return to setup");
        auto lite = w.flow.edition;
        auto full = lite;
        full["offline"] = true;
        full["size"] = 5476227072LL;
        full["parts"] = 3;
        w.setup->found({lite, full});
        auto offline = w.setup->findChild<QCheckBox *>();
        expect(offline && offline->isVisible(), "Offer both editions");
        key(offline, Qt::Key_Space);
        expect(w.flow.edition["offline"].toBool(), "Edition change");
        capture("setup", "offline");
        compatibilityReport();
        repairAccess();
        updatePrompt();
        QFile f(out.filePath(lang + ".json"));
        expect(f.open(QIODevice::WriteOnly) && f.write(QJsonDocument(rows).toJson()) > 0,
               "Cannot save results");
    }

public:
    explicit Scenario(Window &window)
        : w(window), out(w.options["qa"].toString()), lang(w.options["lang"].toString("en")) {}

    int run() {
        try {
            expect(!out.path().isEmpty() && out.mkpath("."), "Bad test folder");
            if (w.flow.demo())
                pages();
            else
                kit();
            closeWindow();
            qInfo() << "OK" << lang << rows.size();
            return 0;
        } catch (const std::exception &e) {
            QFile err(out.filePath(lang + "-error.txt"));
            if (err.open(QIODevice::WriteOnly))
                err.write(e.what());
            qCritical() << e.what();
            return 8;
        }
    }
};
} // namespace view
