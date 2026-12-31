#pragma once
#include "interface.hpp"

namespace view {
class BootGuide final : public QDialog {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    QJsonObject words;
    QStringList links;
    QTextBrowser *guide;
    QStackedWidget *pages;
    QCheckBox *read;
    QLabel *hint, *status;
    QPushButton *save, *next, *back;
    QMap<QString, QPushButton *> actions;
    QSize guideSize;
    bool power = false, uefi = false, loading = true, pending = false, closing = false, locked = false;
    QString action;

    QString t(const QString &key) const { return words.value(key).toString(key); }

    QPushButton *make(const QString &key) {
        auto b = button(t(key));
        b->setAutoDefault(false);
        b->setProperty("action", key);
        if (key == "close")
            connect(b, &QPushButton::clicked, this, &BootGuide::reject);
        return b;
    }

    QWidget *buildGuide() {
        auto page = new QWidget;
        auto box = new QVBoxLayout(page);
        box->addWidget(label(t("title"), "stage"));
        guide = new QTextBrowser;
        guide->setAccessibleName(t("title"));
        guide->setOpenExternalLinks(true);
        guide->setPlainText(t("loading"));
        guide->setMinimumHeight(90);
        guide->document()->setDefaultStyleSheet(
            "p { margin: 0 0 9px; } h3 { color: #7FF0F0; } a { color: #FF8CBE; }");
        box->addWidget(guide, 1);
        read = new QCheckBox(t("read"));
        read->setEnabled(false);
        box->addWidget(read);
        auto row = new QHBoxLayout;
        save = make("save");
        save->setEnabled(false);
        next = make("continue");
        next->setEnabled(false);
        row->addWidget(save);
        row->addStretch();
        row->addWidget(make("close"));
        row->addWidget(next);
        box->addLayout(row);
        connect(save, &QPushButton::clicked, this, [this] { saveGuide(); });
        connect(read, &QCheckBox::toggled, next, &QPushButton::setEnabled);
        connect(next, &QPushButton::clicked, this, [this] {
            if (loading || !read->isChecked())
                return;
            guideSize = size();
            pages->setCurrentIndex(1);
            back->setFocus(Qt::OtherFocusReason);
        });
        return page;
    }

    QWidget *buildActions() {
        auto page = new QWidget;
        auto box = new QVBoxLayout(page);
        box->addWidget(label(t("actions"), "stage"));
        auto viewport = new QScrollArea;
        viewport->setWidgetResizable(true);
        viewport->setFrameShape(QFrame::NoFrame);
        auto inner = new QWidget;
        auto area = new QVBoxLayout(inner);
        area->setContentsMargins(0, 0, 0, 0);
        hint = label("", "dim");
        area->addWidget(hint);
        for (QString key : {"firmware", "startup", "shutdown"}) {
            auto b = make(key);
            b->setToolTip(t(key + "_detail"));
            b->setEnabled(false);
            actions[key] = b;
            area->addWidget(b);
            connect(b, &QPushButton::clicked, this, [this, key] { confirm(key); });
        }
        status = label("", "dim");
        area->addWidget(status);
        area->addStretch();
        viewport->setWidget(inner);
        box->addWidget(viewport, 1);
        auto row = new QHBoxLayout;
        back = make("back");
        row->addWidget(back);
        row->addStretch();
        row->addWidget(make("close"));
        box->addLayout(row);
        connect(back, &QPushButton::clicked, this, [this] {
            if (pending)
                return;
            pages->setCurrentIndex(0);
            resize(guideSize);
            next->setFocus(Qt::OtherFocusReason);
        });
        return page;
    }

    bool writeText(const QString &path) {
        QSaveFile file(path);
        const auto text = (guide->toPlainText() + "\n\n" + links.join("\n") + "\n").toUtf8();
        return file.open(QIODevice::WriteOnly | QIODevice::Text) && file.write(text) == text.size() &&
               file.commit();
    }

    void saveGuide() {
        if (loading)
            return;
        auto path =
            QFileDialog::getSaveFileName(this, t("save"), QDir::home().filePath("FurrOS-USB.txt"), "*.txt");
        if (!path.isEmpty() && !writeText(path))
            message(this, flow.t, t("title"), t("save_error"), QMessageBox::Warning);
    }

    void refresh() {
        for (auto it = actions.cbegin(); it != actions.cend(); ++it) {
            bool supported = it.key() == "shutdown" || uefi;
            it.value()->setVisible(supported);
            it.value()->setEnabled(power && supported && !locked && !pending);
        }
        back->setEnabled(!pending);
    }

    bool ask(const QString &body) {
        return confirmAction(this, flow.t, t(action), body, QMessageBox::Cancel);
    }

    void confirm(const QString &key) {
        if (!power || loading || pending || locked || pages->currentIndex() != 1 || !read->isChecked() ||
            (!uefi && key != "shutdown"))
            return;
        action = key;
        if (ask(t("save_first") + "\n\n" + t(key + "_detail")))
            request(false);
    }

    void request(bool elevated) {
        pending = true;
        refresh();
        status->setText(t("requesting"));
        auto result = flow.client.call(
            "power",
            {{"action", action}, {"elevated", elevated}, {"read", read->isChecked()}, {"confirmed", true}});
        if (result["event"] != "started")
            handle({{"event", "power"}, {"result", "unavailable"}});
    }

    void fit() {
        fitArea(this, true);
        read->setText(wrapped(read, t("read"), qMax(100, width() - 82)));
    }

protected:
    void showEvent(QShowEvent *e) override {
        QDialog::showEvent(e);
        QTimer::singleShot(0, this, [this] { fit(); });
    }

    void reject() override {
        if (pending)
            return;
        if (loading) {
            closing = true;
            setEnabled(false);
            return;
        }
        QDialog::reject();
    }

public:
    BootGuide(QWidget *owner, Flow &f, const QJsonObject &init)
        : QDialog(owner), flow(f), words(init["strings"].toObject()), power(init["power"].toBool()) {
        setObjectName("bootGuide");
        setWindowTitle(t("title"));
        setAttribute(Qt::WA_DeleteOnClose, true);
        setWindowModality(Qt::WindowModal);
        setStyleSheet(R"(
            QDialog#bootGuide { background: #1E1218; }
            QTextBrowser { background: #2A1A22; border: 2px solid #0E080B; border-radius: 12px; padding: 8px; }
            QScrollBar:vertical { width: 10px; background: #1E1218; border-radius: 5px; }
            QScrollBar::handle:vertical { background: #835667; border-radius: 5px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        )");
        auto layout = new QVBoxLayout(this);
        pages = new QStackedWidget;
        layout->addWidget(pages);
        pages->addWidget(buildGuide());
        pages->addWidget(buildActions());
        resize(760, 640);
    }

    void handle(const QJsonObject &event) {
        if (loading) {
            loading = false;
            if (closing) {
                QDialog::reject();
                return;
            }
            if (event["event"] != "guide") {
                guide->setPlainText(t("unavailable"));
                return;
            }
            guide->setHtml(event["body"].toString());
            guide->verticalScrollBar()->setValue(0);
            for (auto url : event["links"].toArray())
                links << url.toString();
            read->setEnabled(true);
            save->setEnabled(true);
            uefi = event["mode"] == "uefi";
            hint->setText(t("action_hint") + (uefi ? QString() : "\n\n" + t("fw_unavailable")));
            refresh();
            return;
        }
        if (!pending)
            return;
        auto result = event["result"].toString("unavailable");
        if (result == "permission") {
            if (ask(t("permission"))) {
                request(true);
                return;
            }
            result = "cancelled";
        }
        pending = false;
        locked = result == "accepted" || result == "uncertain";
        status->setText(t(result));
        refresh();
    }
};
} // namespace view
