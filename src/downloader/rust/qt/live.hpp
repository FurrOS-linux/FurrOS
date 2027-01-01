#pragma once
#include "conditions.hpp"
#include "effects.hpp"

namespace view {
class Live final : public Page {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    std::function<void()> showStart;
    QLabel *title, *notice, *status, *where, *what, *erase;
    QLabel *phase, *detail;
    PawBar *bar;
    QElapsedTimer elapsed;
    QTimer ticker;
    QString currentStage, amount;
    QPushButton *back, *go, *conditions;
    QCheckBox *consent;
    QVBoxLayout *box;
    bool running = false;

    QString msg(const QString &key) const { return flow.liveMessage(key); }

    bool restart() const { return flow.liveState == "ready"; }

    void updateDetail() {
        const auto seconds = elapsed.elapsed() / 1000;
        const auto time = QString("%1:%2").arg(seconds / 60, 2, 10, QChar('0'))
                                         .arg(seconds % 60, 2, 10, QChar('0'));
        auto duration = msg("elapsed").arg(time);
        detail->setText(amount.isEmpty() ? duration : amount + "   ·   " + duration);
    }

    void progress(const QString &stage, double done = 0, double total = 0) {
        if (currentStage != stage) {
            currentStage = stage;
            phase->setText(msg(stage));
            bar->setAccessibleName(phase->text());
            bar->setValue(0);
        }
        if (total > 0 && done >= 0 && done < total) {
            bar->setValue(done / total);
            amount = QString::number(int(100 * done / total)) + "%   ·   " +
                     t.human(done) + " / " + t.human(total);
        } else {
            // Windows and firmware checks have no byte count. Keep the
            // indicator moving until the worker reports its actual outcome.
            amount.clear();
            bar->busy();
        }
        updateDetail();
    }

    void begin() {
        running = true;
        back->setEnabled(false);
        conditions->hide();
        go->setEnabled(false);
        consent->setEnabled(false);
        notice->hide();
        status->hide();
        title->setText(msg(restart() ? "title" : "preparing_title"));
        currentStage.clear();
        elapsed.start();
        progress("preparing");
        phase->show();
        bar->show();
        detail->show();
        ticker.start();
        flow.fit();
        showStart();
    }

    void updateAction() {
        bool actionable = flow.liveState == "offered" || restart();
        go->setVisible(actionable);
        go->setEnabled(!running && actionable && (!restart() || consent->isChecked()));
    }

    void render(const QString &result = {}) {
        running = false;
        ticker.stop();
        const bool rebooting = result == "restarting";
        const bool ready = restart() && (result.isEmpty() || result == "ready");
        bar->setVisible(ready || rebooting);
        phase->setVisible(ready || rebooting);
        detail->setVisible(rebooting);
        if (ready) {
            phase->setText(msg("complete") + "   ·   100%");
            bar->setAccessibleName(phase->text());
            bar->setValue(1);
        } else if (rebooting) {
            progress("restarting");
            ticker.start();
        }
        title->setText(msg(restart() ? "ready" : "title"));
        notice->setText(restart() ? msg("one") : msg("stage") + "\n" + msg("replace"));
        bool failed = !result.isEmpty() && result != "ready" && !rebooting;
        // Leave the actual cause and both exit actions above the fold.
        notice->setVisible(!failed && !rebooting);
        for (auto item : {where, what, erase})
            item->setVisible(flow.canLive());
        status->setStyleSheet(failed && result != "cancelled" ? "color:#FFD396" : "");
        status->setText(failed ? msg(result) : QString());
        status->setVisible(failed);
        conditions->setVisible(failed && result != "cancelled");
        back->setEnabled(!rebooting);
        consent->setChecked(false);
        consent->setVisible(restart());
        consent->setEnabled(true);
        go->setText(msg(restart() ? "restart" : "prepare"));
        updateAction();
        flow.fit();
        if (isVisible() && restart())
            consent->setFocus(Qt::OtherFocusReason);
        if (!result.isEmpty())
            showStart();
    }

    void proceed() {
        if (!flow.canLive() || !go->isEnabled() || go->isHidden() || running)
            return;
        if (restart() && !consent->isChecked())
            return;
        if (!restart() && flow.liveState != "offered")
            return;
        begin();
        auto response = flow.client.call(
            "live",
            {{"restart", restart()}, {"confirmed", !restart() || consent->isChecked()}, {"lang", t.code}});
        if (response["event"] != "started")
            handle({{"state", "failed"}});
    }

public:
    explicit Live(Flow &f, std::function<void()> inspect, std::function<void()> reset)
        : Page(f.t), flow(f), showStart(std::move(reset)) {
        box = new QVBoxLayout(this);
        box->setContentsMargins(52, 48, 52, 32);
        title = label("", "title");
        box->addWidget(title);
        auto activity = new QVBoxLayout;
        activity->setSpacing(0);
        phase = label("", "stage");
        phase->setStyleSheet("color:#7FF0F0");
        bar = new PawBar;
        detail = label("", "dim");
        detail->setAlignment(Qt::AlignHCenter);
        activity->addWidget(phase);
        activity->addWidget(bar);
        activity->addWidget(detail);
        box->addLayout(activity);
        ticker.setInterval(1000);
        connect(&ticker, &QTimer::timeout, this, [this] { updateDetail(); });
        where = label(msg("where"), "stage");
        what = label(msg("what"));
        box->addWidget(where);
        box->addWidget(what);
        erase = label(msg("erase"));
        erase->setStyleSheet("color:#FFD396");
        box->addWidget(erase);
        notice = label("", "dim");
        box->addWidget(notice);
        status = label("");
        status->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
        box->addWidget(status);
        conditions = button(conditionText(flow)["title"].toString());
        box->addWidget(conditions, 0, Qt::AlignLeft);
        connect(conditions, &QPushButton::clicked, this, [inspect] { inspect(); });
        box->addStretch();
        consent = new EditionCheck(msg("consent"));
        connect(consent, &QCheckBox::toggled, this, [this] { updateAction(); });
        box->addWidget(consent);
        auto row = new QHBoxLayout;
        back = button(msg("back"));
        go = button("", "go");
        connect(back, &QPushButton::clicked, this, [this] {
            if (!running)
                flow.display("done");
        });
        connect(go, &QPushButton::clicked, this, [this] { proceed(); });
        row->addWidget(back);
        row->addStretch();
        row->addWidget(go);
        adapt(row);
        box->addLayout(row);
    }

    void enter() override { render(); }

    void fit(int w, int h) override {
        Page::fit(w, h);
        box->setSpacing(h < 560 ? 6 : 16);
    }

    void handle(const QJsonObject &event) {
        if (!running)
            return;
        if (event["event"] == "live_progress") {
            progress(event["stage"].toString(), event["done"].toDouble(), event["total"].toDouble());
            return;
        }
        auto state = event["state"].toString(restart() ? "uncertain" : "failed");
        if (state == "ready" || event["can_restart"].toBool())
            flow.liveState = "ready";
        else if (state == "cancelled" || state == "blocked" || state == "failed")
            flow.liveState = "offered";
        else
            flow.liveState = "stopped";
        render(state);
    }
};
} // namespace view
