#pragma once
#include "interface.hpp"
#include "effects.hpp"
#include <numeric>
#include <random>

namespace view {
class Download final : public Page {
    Flow &flow;
    QLabel *stage, *pct, *info, *note;
    PawBar *bar;
    QPushButton *stop;
    QWidget *scene;
    Actor *lapa, *pixie, *danyok;
    DiscMerge *disc;
    Bubble *tip;
    QTimer tipTimer;
    int index = 0;
    QList<int> tips;
    QList<double> speeds;
    QString mode, title;
    bool writing = false;

    void arrange() {
        auto h = scene->height(), w = scene->width();
        auto place = [this, w](QWidget *widget, int x, int y, bool active = true) {
            if (widget == disc)
                widget->move(x, y);
            else
                static_cast<Actor *>(widget)->place({x, y});
            widget->setVisible(active && y >= 0 && x >= 0 && x + widget->width() <= w);
        };
        bool joining = mode == "join" && w >= 780;
        place(pixie, 30, h - pixie->height() - 24, w >= 470);
        place(disc, int(w * .30), h - disc->height() - 60, joining);
        place(danyok, int(w * .56), h - danyok->height() - 24, joining);
        place(lapa, w - lapa->width() - 40, h - lapa->height() - 24);
        if (!tip->isHidden()) {
            auto actor = joining ? danyok : pixie;
            tip->aim(actor);
            if (actor->isHidden() || tip->y() < 0 || tip->width() > w)
                tip->hide();
        }
    }

    void say(Actor *actor, const QString &who, const QString &line, const QColor &accent) {
        if (actor->isHidden() || !isVisible())
            return;
        tip->say(actor, t(who), t(line), accent);
        if (tip->y() < 0)
            tip->hide();
    }

    void next() {
        if (writing || (!mode.isEmpty() && mode != "download"))
            return;
        say(pixie, "pixie", "tip_" + QString::number(tips.at(index)), cyan);
        index = (index + 1) % tips.size();
        pixie->hop(18);
    }

    void setMode(const QString &step) {
        mode = step;
        tip->hide();
        if (!writing)
            note->clear();
        static const QMap<QString, QString> names = {{"join", "joining"},
                                                     {"write", "writing"},
                                                     {"verify-usb", "verifying_usb"},
                                                     {"prepare-usb", "authorizing"},
                                                     {"recover-usb", "reset_usb"},
                                                     {"reopen-usb", "reopen_usb"},
                                                     {"repair-usb", "rewrite_usb"},
                                                     {"wait-usb", "wait_usb"},
                                                     {"mirrors", "connecting"}};
        stage->setText(step == "check"        ? t(writing ? "check_write" : "checking")
                       : names.contains(step) ? t(names[step])
                                              : title);
        lapa->setImage(step == "join"    ? "lapa-heart-ny.png"
                       : step == "check" ? "lapa-sip-ny.png"
                                         : "lapa-timer-ny.png");
        arrange();
        if (step == "join" && !danyok->isHidden()) {
            danyok->enter({danyok->home.x(), scene->height() + 10}, danyok->home);
            QTimer::singleShot(500, this, [this] {
                if (mode == "join")
                    say(danyok, "danyok", "join_tip", lemon);
            });
        }
        lapa->hop();
    }

protected:
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (obj == scene && event->type() == QEvent::Resize)
            arrange();
        return Page::eventFilter(obj, event);
    }

public:
    explicit Download(Flow &f) : Page(f.t), flow(f) {
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 44, 56, 30);
        stage = label("", "stage");
        pct = label("0%", "big");
        bar = new PawBar;
        outer->addWidget(stage);
        outer->addWidget(pct);
        outer->addWidget(bar);
        auto row = new QHBoxLayout;
        info = label("", "dim");
        row->addWidget(info, 1);
        stop = button(t("pause"));
        shadow(stop, 4);
        connect(stop, &QPushButton::clicked, this, [this] {
            stop->setEnabled(false);
            flow.action("cancel");
        });
        row->addWidget(stop, 0, Qt::AlignTop);
        outer->addLayout(row);
        note = label("", "dim");
        note->setStyleSheet("color:#ffbe5a;font-size:14px;");
        outer->addWidget(note);
        scene = new QWidget(this);
        outer->addWidget(scene, 1);
        lapa = new Actor("lapa-timer-ny.png", 210, scene);
        pixie = new Actor("pixie.png", 80, scene, false, .23);
        danyok = new Actor("danyok.png", 200, scene, true, .62);
        danyok->hide();
        disc = new DiscMerge(scene);
        disc->hide();
        tip = new Bubble(scene);
        tip->hide();
        for (int i = 0; i < 11; ++i)
            tips << i;
        std::shuffle(tips.begin(), tips.end(), *QRandomGenerator::global());
        connect(&tipTimer, &QTimer::timeout, this, &Download::next);
        scene->installEventFilter(this);
    }

    void writeMode(bool value) { writing = value; }

    void explainWrite() {
        if (writing)
            note->setText(t("finish_write"));
    }

    void enter() override {
        mode.clear();
        speeds.clear();
        bar->setValue(0);
        disc->setValue(0);
        pct->setText("0%");
        note->clear();
        info->setText(t("connecting"));
        title = t("downloading");
        if (flow.edition["choice"].toBool())
            title += flow.edition["offline"].toBool() ? " · Offline" : " · Lite";
        stage->setText(writing ? t("check_write") : title);
        lapa->setImage("lapa-timer-ny.png");
        arrange();
        if (!pixie->isHidden())
            pixie->enter({-200, pixie->home.y()}, pixie->home);
        QTimer::singleShot(1200, this, [this] {
            if (isVisible())
                next();
        });
        tipTimer.start(10000);
        stop->setEnabled(!writing);
    }

    void progress(const QJsonObject &event) {
        auto step = event["stage"].toString();
        if (step != mode)
            setMode(step);
        double total = qMax(0., event["total"].toDouble()),
               done = qBound(0., event["done"].toDouble(), total);
        double speed = event["speed"].toDouble(), frac = total > 0 ? done / total : 0.;
        auto value = t.human(done) + " / " + t.human(total);
        if (step == "download" && speed > 0) {
            speeds.append(speed);
            if (speeds.size() > 25)
                speeds.removeFirst();
        }
        if (step == "download" && !speeds.isEmpty()) {
            auto avg = std::accumulate(speeds.begin(), speeds.end(), 0.) / speeds.size();
            auto left = qint64((total - done) / avg);
            value += " · " + t.human(avg) + "/" + t("sec") +
                     t("eta", QString::number(left / 60), QString::number(left % 60));
        } else if (step == "wait-usb")
            value += t("waiting_seconds", QString::number(int(speed)));
        info->setText(value);
        pct->setText(QString::number(int(frac * 100)) + "%");
        if (step == "mirrors" || total <= 0)
            bar->busy();
        else
            bar->setValue(frac);
        if (step == "join")
            disc->setValue(frac);
    }

    void leave() override {
        tipTimer.stop();
        tip->hide();
    }
};
} // namespace view
