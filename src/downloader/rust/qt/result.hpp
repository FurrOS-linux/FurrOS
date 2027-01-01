#pragma once
#include "repair.hpp"
#include "interface.hpp"
#include "effects.hpp"
#include "guide.hpp"

namespace view {
class Done final : public Page {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    QLabel *title, *path, *next;
    PawBar *checking;
    QPushButton *open, *usb, *boot, *live;
    QPointer<BootGuide> dialog;
    QBoxLayout *row;
    QList<Actor *> cast;
    Confetti *confetti;
    bool art = false;

    void arrange(bool enter = false) {
        int i = 0;
        for (auto actor : cast) {
            int offset[] = {-330, 170, -70};
            int x = qBound(0, width() / 2 + offset[i], qMax(0, width() - actor->width()));
            QPoint pos(x, height() - actor->height() - 102 -
                              (live->isHidden() ? 0 : live->sizeHint().height() + 16));
            if (!art || !checking->isHidden() || pos.y() < next->geometry().bottom() - 10) {
                actor->hide();
                ++i;
                continue;
            }
            if (enter) {
                actor->enter({x, height() + 10}, pos, 700, 200 + i * 220);
                for (auto delay : {1300, 2600})
                    QTimer::singleShot(delay + i * 260, actor, [actor] {
                        if (actor->isVisible())
                            actor->hop();
                    });
            } else if (!actor->isVisible() || pos != actor->home) {
                actor->place(pos);
                actor->show();
            }
            ++i;
        }
    }

protected:
    void resizeEvent(QResizeEvent *) override {
        confetti->setGeometry(rect());
        arrange();
    }

public:
    void handle(const QJsonObject &event) {
        if (dialog)
            dialog->handle(event);
    }

    explicit Done(Flow &f, std::function<void()> inspect) : Page(f.t), flow(f) {
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 44, 56, 30);
        title = label(t("ready"), "title");
        outer->addWidget(title, 0, Qt::AlignHCenter);
        path = label("", "dim");
        next = label("", "dim");
        for (auto l : {path, next}) {
            l->setAlignment(Qt::AlignHCenter);
            l->setTextFormat(Qt::PlainText);
            l->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
            outer->addWidget(l);
        }
        checking = new PawBar;
        checking->busy();
        checking->hide();
        outer->addWidget(checking);
        outer->addStretch();
        live = button(flow.liveMessage("offer"), "go");
        live->hide();
        outer->addWidget(live, 0, Qt::AlignHCenter);
        connect(live, &QPushButton::clicked, this, [this, inspect] {
            if (!live->isVisible() || !flow.verified() || flow.written)
                return;
            if (flow.canLive())
                flow.display("live");
            else if (flow.liveState == "unavailable")
                inspect();
        });
        row = new QHBoxLayout;
        row->addStretch();
        open = button(t("open_folder"));
        usb = button(t("usb"), "go");
        auto close = button(t("close"));
        boot = button(t("boot_guide"), "go");
        boot->hide();
        for (auto b : {open, usb, boot, close})
            row->addWidget(b);
        row->addStretch();
        outer->addLayout(row);
        adapt(row, true);
        connect(boot, &QPushButton::clicked, this, [this] {
            if (dialog || !flow.written || boot->isHidden() || !flow.options["windows"].toBool())
                return;
            auto init = flow.client.call("boot_guide", {{"lang", t.code}});
            if (init["event"] != "loading")
                return;
            dialog = new BootGuide(this, flow, init);
            dialog->open();
        });
        connect(usb, &QPushButton::clicked, this, [this] {
            if (flow.verified())
                flow.display("usb");
        });
        connect(close, &QPushButton::clicked, this, [this] { flow.close(); });
        connect(open, &QPushButton::clicked, this, [this] {
            if (!flow.verified())
                return;
            auto dir = QFileInfo(flow.image["path"].toString()).absolutePath();
            QDesktopServices::openUrl(QUrl::fromLocalFile(dir));
        });
        cast = {new Actor("yuki.png", 250, this), new Actor("pixie.png", 80, this, false, .23),
                new Actor("danyok.png", 210, this)};
        for (auto a : cast)
            a->hide();
        confetti = new Confetti(this);
    }

    void fit(int w, int h) override {
        Page::fit(w, h);
        art = w >= 650 && h >= (live->isHidden() ? 450 : 580) && row->direction() == QBoxLayout::LeftToRight;
        if (isVisible())
            arrange();
    }

    void offer() {
        const bool check = flow.options["live_capable"].toBool() && flow.verified() && !flow.written &&
                           flow.liveState != "stopped";
        const bool blocked = check && flow.liveState == "unavailable";
        checking->setVisible(check && flow.liveState.isEmpty());
        live->setVisible(flow.canLive() || check);
        live->setEnabled(flow.canLive() || blocked);
        live->setText(flow.liveMessage(blocked ? "why" : "offer"));
        if (flow.canLive() || check)
            next->setText(flow.liveMessage(flow.canLive() ? "either" : blocked ? "unavailable" : "scanning"));
        checking->setAccessibleName(next->text());
        flow.fit();
    }

    void enter() override {
        auto value = flow.image["path"].toString();
        path->setToolTip(value);
        int room =
            qMax(100, width() - layout()->contentsMargins().left() - layout()->contentsMargins().right());
        path->setText(path->fontMetrics().elidedText(value, Qt::ElideMiddle, room));
        title->setText(t(flow.written ? "usb_ready" : "ready"));
        bool windowsWritten = flow.written && flow.options["windows"].toBool();
        boot->setVisible(windowsWritten);
        open->setVisible(!windowsWritten);
        open->setEnabled(flow.verified());
        usb->setVisible(!flow.written && flow.verified() && flow.options["usb"].toBool());
        next->setText(flow.written       ? t(windowsWritten ? "guide_first" : "insert")
                      : !usb->isHidden() ? t("install")
                                         : QString());
        offer();
        layout()->activate();
        arrange(true);
        for (auto delay : {400, 1400})
            QTimer::singleShot(delay, this, [this] {
                if (isVisible())
                    confetti->burst();
            });
    }
};

inline QString diagnostics(const Flow &f, const QJsonObject &error) {
    return QStringList{"FurrOS Downloader " + f.options["app"].toString(),
                       QSysInfo::productType() + " " + QSysInfo::productVersion() + " " +
                           QSysInfo::currentCpuArchitecture(),
                       "Qt " + QString(qVersion()),
                       f.edition["tag"].toString(),
                       error["task"].toString(),
                       error["message"].toString()}
        .join("\n");
}

class ErrorPage final : public Page {
    Flow &flow;
    Actor *lapa;
    QLabel *msg;
    QPushButton *copy;
    QString details;

protected:
    void resizeEvent(QResizeEvent *) override {
        lapa->setVisible(width() >= 820 && height() >= 520);
        lapa->move(width() - lapa->width() - 60, height() - lapa->height() - 94);
    }

public:
    explicit ErrorPage(Flow &f) : Page(f.t), flow(f) {
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 60, 56, 30);
        outer->addWidget(label(t("error"), "title"));
        msg = label("", "stage");
        msg->setTextFormat(Qt::PlainText);
        outer->addWidget(msg);
        outer->addWidget(repairPanel(flow));
        outer->addStretch();
        auto row = new QHBoxLayout;
        auto again = button(t("retry"), "go");
        copy = button(t("copy"));
        auto close = button(t("close"));
        connect(again, &QPushButton::clicked, this, [this] { flow.display("setup"); });
        connect(copy, &QPushButton::clicked, this, [this] { copyText(copy, details, t); });
        connect(close, &QPushButton::clicked, this, [this] { flow.close(); });
        for (auto btn : {again, copy, close})
            row->addWidget(btn);
        row->addStretch();
        outer->addLayout(row);
        adapt(row);
        lapa = new Actor("lapa-grr.png", 280, this);
        lapa->lower();
    }

    void error(const QJsonObject &e) {
        msg->setText(e["message"].toString());
        details = diagnostics(flow, e);
        copy->setText(t("copy"));
    }

    void enter() override {
        QTimer::singleShot(300, lapa, [this] {
            if (isVisible())
                lapa->shake();
        });
    }
};
} // namespace view
