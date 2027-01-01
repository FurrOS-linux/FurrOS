#pragma once
#include "interface.hpp"
#include "conditions.hpp"
#include "repair.hpp"

namespace view {
class Setup final : public Page {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    QPointer<Conditions> conditions;
    QPushButton *compatibility, *update;
    bool checkedUpdates = false, silent = false;
    QSettings settings{"FurrOS", "Downloader"};
    Actor *lapa;
    Bubble *bubble;
    QLabel *title, *baseTitle, *build, *sizeText, *saved, *hint;
    QWidget *panel, *bases;
    QSpacerItem *titleSpace, *actionSpace;
    QPushButton *go, *existing, *retry;
    QMap<QString, QPushButton *> baseButtons;
    EditionCheck *offline;
    QLineEdit *folder;
    QTimer scan;
    QList<QWidget *> downloadActions;
    qint64 serial = 0;
    QJsonArray builds;
    int index = -1;
    bool resume = false;
    bool ready = false;
    QString repo;

    bool fullKit() const { return flow.options["full_kit"].toBool() && !flow.demo(); }

    QString localHint() const { return fullKit() ? flow.liveMessage("local_pair_hint") : t("local_hint"); }

    bool mediaKit() const { return !flow.options["media_dir"].toString().isEmpty(); }

    QString folderPath() const {
        auto value = folder->text().trimmed();
        return value.isEmpty() ? "." : value;
    }

    QPoint spot() const { return {width() - lapa->width() - 50, height() - lapa->height() - 24}; }

    bool room() const {
        auto right = layout()->contentsMargins().left() + panel->maximumWidth();
        return width() - right >= qMax(lapa->width() + 70, bubble->preferred + 40);
    }

    void fitCard() {
        const auto m = layout()->contentsMargins();
        const int area = qMin(panel->maximumWidth(), width() - m.left() - m.right());
        if (area <= 0)
            return;
        auto h = panel->layout()->totalHeightForWidth(area);
        if (h > 0 && panel->minimumHeight() != h)
            panel->setMinimumHeight(h);
    }

    int findBuild(const QString &base, bool full) const {
        for (int i = 0; i < builds.size(); ++i) {
            auto b = builds.at(i).toObject();
            if (b["base"].toString() == base && b["offline"].toBool() == full)
                return i;
        }
        return -1;
    }

    void selectBase(const QString &base, bool full) {
        int next = findBuild(base, full);
        if (next < 0)
            next = findBuild(base, !full);
        if (next < 0)
            return;
        index = next;
        auto b = builds.at(index).toObject();
        flow.edition = b;
        if (conditions)
            conditions->updateSize(b["size"].toInteger());
        for (auto it = baseButtons.begin(); it != baseButtons.end(); ++it)
            it.value()->setChecked(it.key() == base);
        const bool multiple = findBuild("ubuntu", true) >= 0 || findBuild("ubuntu", false) >= 0;
        bases->setVisible(multiple && (findBuild("arch", false) >= 0 || findBuild("arch", true) >= 0));
        baseTitle->setVisible(!bases->isHidden());
        build->setText(b["title"].toString());
        sizeText->setText(t("size", t.human(b["size"].toDouble()), QString::number(b["parts"].toInt())));
        const auto isOffline = b["offline"].toBool();
        const bool choice = findBuild(base, !isOffline) >= 0;
        flow.edition["choice"] = choice;
        QSignalBlocker block(offline);
        offline->setVisible(choice);
        offline->setChecked(isOffline);
        hint->setVisible(choice || isOffline || mediaKit());
        hint->setText(t(!isOffline ? "lite" : choice && !fullKit() ? "space_lite" : "offline_only"));
        go->setEnabled(true);
        existing->setEnabled(!flow.demo());
        queue();
        flow.fit();
        QTimer::singleShot(500, this, [this, next] {
            if (isVisible() && index == next && room())
                bubble->say(lapa, t("lapa"), mediaKit() ? localHint() : t("found"));
        });
    }

    void queue() {
        ++serial;
        if (index < 0 || flow.demo())
            return;
        if (mediaKit()) {
            go->setText(t("verify_kit"));
            saved->setText(localHint());
            saved->show();
            return;
        }
        go->setText(t("download"));
        saved->setText(t("search_saved"));
        saved->show();
        scan.start(250);
    }

    void browse() {
        auto dir = QFileDialog::getExistingDirectory(this, t("folder"), folder->text());
        if (!dir.isEmpty())
            folder->setText(dir);
    }

    void local() {
        auto path = QFileDialog::getOpenFileName(this, t("choose_iso"), folder->text(), "ISO (*.iso)");
        if (!path.isEmpty())
            start(path);
    }

    void start(const QString &local = {}) {
        if (index < 0 || flow.repairBusy || flow.updateBusy)
            return;
        if (mediaKit() && local.isEmpty()) {
            const auto image = QDir(folderPath()).filePath(flow.edition["name"].toString());
            if (QFileInfo(image).isFile())
                start(image);
            else
                this->local();
            return;
        }
        // Pick the edition of a manually selected image, including a renamed
        // file. Size is unique in the manifest. Rust still checks the full hash.
        if (fullKit() && !local.isEmpty()) {
            const auto bytes = QFileInfo(local).size();
            for (const auto &item : builds) {
                const auto edition = item.toObject();
                if (edition["size"].toInteger() == bytes) {
                    selectBase(edition["base"].toString(), edition["offline"].toBool());
                    break;
                }
            }
        }
        resume = false;
        if (!flow.demo() && local.isEmpty()) {
            settings.setValue("downloadFolder", QDir(folderPath()).absolutePath());
            settings.setValue("resumeDownload", true);
            settings.setValue("resumeRepository", repo);
            settings.setValue("resumeTag", flow.edition["tag"].toString());
            settings.setValue("resumeBase", flow.edition["base"].toString());
            if (flow.edition["base"] == "arch")
                settings.setValue("offline", offline->isChecked());
            settings.sync();
        }
        flow.written = false;
        flow.image = {};
        QJsonObject args{{"index", index}, {"folder", folderPath()}};
        if (!local.isEmpty())
            args["local"] = local;
        flow.action("start", args);
    }

    void checkUpdates(bool background = false) {
        if (!isVisible() || update->isHidden() || !update->isEnabled() || flow.repairBusy || flow.updateBusy)
            return;
        silent = background;
        update->setEnabled(false);
        auto result = flow.client.call("check_update");
        if (result["event"] != "started")
            updates(result);
    }

    void autoCheck() {
        if (!checkedUpdates && !update->isHidden()) {
            checkedUpdates = true;
            QTimer::singleShot(0, this, [this] { checkUpdates(true); });
        }
    }

    void updateError(const QJsonObject &event) {
        QMessageBox box(QMessageBox::Warning, "FurrOS Downloader", t("update_failed"), QMessageBox::Ok, this);
        box.button(QMessageBox::Ok)->setText(t("close"));
        box.setDetailedText(event["message"].toString());
        box.exec();
    }

    void clearSelection() {
        index = -1;
        builds = {};
        flow.edition = {};
        leave();
        retry->hide();
        saved->hide();
        offline->hide();
        hint->hide();
        bases->hide();
        baseTitle->hide();
        bubble->hide();
        build->setText(t("finding"));
        sizeText->clear();
        go->setEnabled(false);
        existing->setEnabled(false);
    }

    void lookup() {
        clearSelection();
        for (auto item : downloadActions)
            item->show();
        flow.action("find");
    }

public:
    void updates(const QJsonObject &event) {
        const auto name = event["event"].toString();
        update->setEnabled(true);
        if (flow.updateBusy) {
            flow.updateBusy = false;
            window()->setEnabled(true);
            update->setText(t("check_updates"));
            if (name == "upgraded")
                window()->close();
            else
                updateError(event);
            return;
        }
        const bool quiet = silent;
        silent = false;
        if (!isVisible() || flow.repairBusy || QApplication::activeModalWidget())
            return;
        if (name == "error") {
            if (!quiet)
                updateError(event);
            return;
        }
        const auto version = event["version"].toString();
        if (version.isEmpty()) {
            if (!quiet)
                message(this, t, "FurrOS Downloader", t("current"));
            return;
        }
        flow.updateBusy = true;
        if (!confirmAction(this, t, "FurrOS Downloader", t("update_ask", version))) {
            flow.updateBusy = false;
            return;
        }
        window()->setEnabled(false);
        update->setText(t("updating"));
        auto result = flow.client.call("apply_update", {{"version", version}, {"confirmed", true}});
        if (result["event"] != "started")
            updates(result);
    }

    void report(const QJsonObject &event) {
        if (!conditions)
            return;
        auto dialog = conditions.data();
        if (dialog->dismissed())
            conditions.clear();
        dialog->handle(event);
    }

    void showConditions(bool live = false) {
        if (compatibility->isHidden() && !(live && flow.verified() && flow.options["windows"].toBool()))
            return;
        auto size = flow.edition["size"].toInteger();
        if (conditions) {
            conditions->reopen(size);
            return;
        }
        conditions = new Conditions(window(), flow, size);
        connect(conditions, &QDialog::finished, this, [this] { conditions.clear(); });
        conditions->show();
    }

    explicit Setup(Flow &f) : Page(f.t), flow(f) {
        repo = flow.options["repo"].toString();
        resume = !mediaKit() && !flow.demo() && settings.value("resumeDownload", false).toBool() &&
                 settings.value("resumeRepository").toString() == repo;
        lapa = new Actor("lapa-hoodie-ny.png", 300, this);
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 46, 56, 40);
        title = label("FurrOS 1.0", "title");
        baseTitle = label(t("base"), "dim");
        baseTitle->hide();
        outer->addWidget(title);
        outer->addWidget(baseTitle);
        titleSpace = new QSpacerItem(0, 22);
        outer->addSpacerItem(titleSpace);
        panel = card();
        panel->setMaximumWidth(560);
        auto cl = new QVBoxLayout(panel);
        cl->setContentsMargins(24, 20, 24, 22);
        cl->setSpacing(10);
        auto channel = flow.options["channel"].toString();
        if (!channel.isEmpty()) {
            auto version = flow.options["version"].toString();
            cl->addWidget(label(t(channel, version), "dim"));
        }
        retry = button(t("retry"));
        retry->hide();
        cl->addWidget(retry);
        connect(retry, &QPushButton::clicked, this, &Setup::lookup);
        bases = new QWidget;
        auto choices = new QHBoxLayout(bases);
        choices->setContentsMargins(0, 0, 0, 0);
        for (const auto &code : QStringList{"ubuntu", "arch"}) {
            auto column = new QVBoxLayout;
            auto btn = button(code == "arch" ? "Arch Linux" : "Ubuntu LTS");
            baseButtons.insert(code, btn);
            btn->setCheckable(true);
            connect(btn, &QPushButton::clicked, this, [this, code] {
                resume = false;
                selectBase(code, settings.value("offline", true).toBool());
            });
            column->addWidget(btn);
            column->addWidget(label(t(code + "_hint"), "dim"));
            column->addStretch();
            choices->addLayout(column, 1);
        }
        bases->hide();
        cl->addWidget(bases);
        build = label(t("finding"), "stage");
        build->setTextFormat(Qt::PlainText);
        sizeText = label("", "dim");
        saved = label("", "dim");
        saved->hide();
        cl->addWidget(build);
        cl->addWidget(sizeText);
        cl->addWidget(saved);
        offline = new EditionCheck(t("offline"));
        offline->setToolTip(t("offline_tooltip"));
        offline->hide();
        cl->addWidget(offline);
        connect(offline, &QCheckBox::toggled, this, [this](bool on) {
            resume = false;
            selectBase(flow.edition["base"].toString(), on);
        });
        hint = label("", "dim");
        hint->hide();
        cl->addWidget(hint);
        cl->addSpacing(6);
        auto where = label(t(mediaKit() ? "local_folder" : "where"), "dim");
        cl->addWidget(where);
        auto row = new QHBoxLayout;
        auto dir = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
        if (dir.isEmpty() || !QDir(dir).exists())
            dir = QDir::homePath();
        folder = new QLineEdit(mediaKit() ? flow.options["media_dir"].toString()
                                           : flow.demo() ? dir : settings.value("downloadFolder", dir).toString());
        where->setBuddy(folder);
        folder->setAccessibleName(where->text());
        auto pick = button(t("browse"));
        connect(pick, &QPushButton::clicked, this, &Setup::browse);
        row->addWidget(folder, 1);
        row->addWidget(pick);
        cl->addLayout(row);
        outer->addWidget(panel);
        actionSpace = new QSpacerItem(0, 26);
        outer->addSpacerItem(actionSpace);
        go = button(t("download"), "go");
        go->setEnabled(false);
        glow(go);
        go->setCursor(Qt::PointingHandCursor);
        connect(go, &QPushButton::clicked, this, [this] { start(); });
        outer->addWidget(go, 0, Qt::AlignLeft);
        existing = button(fullKit() ? flow.liveMessage("local_pick") : t("existing"));
        existing->setEnabled(false);
        downloadActions = {where, folder, pick, go, existing, sizeText};
        connect(existing, &QPushButton::clicked, this, &Setup::local);
        auto options = new QHBoxLayout;
        options->addWidget(existing);
        compatibility = button(conditionText(flow)["title"].toString());
        compatibility->setVisible(flow.options["windows"].toBool() && !flow.demo() && (channel != "preview" || flow.options["live_capable"].toBool()));
        connect(compatibility, &QPushButton::clicked, this, &Setup::showConditions);
        options->addWidget(compatibility);
        options->addStretch();
        outer->addLayout(options);
        adapt(options);
        if (!mediaKit())
            outer->addWidget(repairPanel(flow));
        update = button(t("check_updates"));
        outer->addWidget(update, 0, Qt::AlignLeft);
        update->setVisible(flow.options["updates"].toBool());
        connect(update, &QPushButton::clicked, this, [this] { checkUpdates(); });
        outer->addStretch();
        bubble = new Bubble(this, 300);
        bubble->hide();
        scan.setSingleShot(true);
        connect(&scan, &QTimer::timeout, this, [this] {
            if (isVisible() && index >= 0)
                flow.action("inspect", {{"index", index}, {"folder", folderPath()}, {"serial", serial}});
        });
        connect(folder, &QLineEdit::textChanged, this, [this] {
            resume = false;
            queue();
        });
        connect(folder, &QLineEdit::returnPressed, this, [this] {
            if (go->isEnabled())
                start();
        });
        ready = true;
    }

    void found(const QJsonArray &values) {
        retry->hide();
        for (auto item : downloadActions)
            item->show();
        builds = values;
        if (builds.isEmpty()) {
            failed(t("error"));
            return;
        }
        const auto first = builds.first().toObject();
        if (resume && settings.value("resumeTag").toString() != first["tag"].toString())
            resume = false;
        auto base = resume ? settings.value("resumeBase", "arch").toString() : QString("arch");
        if (findBuild(base, true) < 0 && findBuild(base, false) < 0) {
            resume = false;
            base = first["base"].toString();
        }
        bool full = !flow.demo() && settings.value("offline", true).toBool();
        if (fullKit() && mediaKit()) {
            // Prefer the ISO next to the portable EXE. Default to Lite when
            // both are present or when the user will select one elsewhere.
            auto present = [&](bool offline) {
                const auto i = findBuild(base, offline);
                return i >= 0 && QFileInfo(QDir(folderPath()).filePath(
                           builds.at(i).toObject()["name"].toString())).isFile();
            };
            full = !present(false) && present(true);
        }
        selectBase(base, full);
        autoCheck();
    }

    void failed(const QString &reason) {
        clearSelection();
        for (auto item : downloadActions)
            item->hide();
        build->setText(reason);
        retry->show();
        flow.fit();
        retry->setFocus();
        autoCheck();
    }

    void checked(const QJsonObject &s) {
        if (!isVisible() || s["serial"].toInteger() != serial)
            return;
        auto complete = s["iso"].toBool();
        QStringList lines;
        if (complete) {
            lines << t("reuse_found");
        } else {
            if (s["verified"].toInteger() > 0)
                lines << t("parts", t.human(s["verified"].toDouble()));
            if (s["pending"].toInteger() > 0)
                lines << t("saved", t.human(s["pending"].toDouble()));
        }
        saved->setVisible(!lines.isEmpty());
        saved->setText(lines.join("\n"));
        go->setText(t(complete ? "reuse" : lines.isEmpty() ? "download" : "resume"));
        flow.fit();
        if (resume && !lines.isEmpty())
            start();
    }

    void clearResume() {
        if (!mediaKit() && !flow.demo())
            settings.setValue("resumeDownload", false);
        resume = false;
    }

    void enter() override {
        if (room()) {
            auto end = spot();
            lapa->enter({width() + 10, end.y()}, end);
        } else {
            lapa->hide();
            bubble->hide();
        }
        if (index < 0)
            lookup();
        else
            selectBase(flow.edition["base"].toString(), offline->isChecked());
    }

    void leave() override {
        scan.stop();
        ++serial;
    }

    void fit(int w, int h) override {
        Page::fit(w, h);
        auto compact = h < 780, small = h < 600;
        if (compact) {
            auto side = w < 820 ? 20 : 38;
            layout()->setContentsMargins(side, small ? 10 : 20, side, 20);
        }
        title->setVisible(!small);
        titleSpace->changeSize(0, small ? 0 : compact ? 6 : 22);
        actionSpace->changeSize(0, compact ? 10 : 26);
        layout()->invalidate();
        panel->layout()->setSpacing(compact ? 6 : 10);
        panel->layout()->setContentsMargins(compact ? QMargins(16, 12, 16, 14) : QMargins(24, 20, 24, 22));
        fitCard();
    }

protected:
    bool event(QEvent *e) override {
        if (ready && e->type() == QEvent::LayoutRequest)
            fitCard();
        return Page::event(e);
    }

    void resizeEvent(QResizeEvent *) override {
        fitCard();
        if (!room()) {
            lapa->hide();
            bubble->hide();
            return;
        }
        lapa->show();
        if (lapa->home != spot())
            lapa->place(spot());
        if (bubble->isVisible())
            bubble->aim(lapa);
    }
};
} // namespace view
