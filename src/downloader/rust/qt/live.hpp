#pragma once
#include "conditions.hpp"

namespace view {
class Live final : public Page {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    QLabel *title, *notice, *status, *where, *what, *erase;
    QPushButton *back, *go, *conditions;
    QCheckBox *consent;
    QVBoxLayout *box;
    bool running = false;

    QString msg(const QString &key) const { return flow.liveMessage(key); }

    bool restart() const { return flow.liveState == "ready"; }

    void updateAction() {
        bool actionable = flow.liveState == "offered" || restart();
        go->setVisible(actionable);
        go->setEnabled(!running && actionable && (!restart() || consent->isChecked()));
    }

    void render(const QString &result = {}) {
        running = false;
        title->setText(msg(restart() ? "ready" : "title"));
        notice->setText(restart() ? msg("one") : msg("stage") + "\n" + msg("replace"));
        bool failed = !result.isEmpty() && result != "ready";
        // Leave the actual cause and both exit actions above the fold.
        notice->setVisible(!failed);
        for (auto item : {where, what, erase})
            item->setVisible(flow.canLive());
        status->setStyleSheet(failed && result != "cancelled" && result != "restarting" ? "color:#FFD396"
                                                                                        : "");
        status->setText(failed ? msg(result) : QString());
        status->setVisible(failed);
        conditions->setVisible(failed && result != "cancelled" && result != "restarting");
        back->setEnabled(result != "restarting");
        consent->setChecked(false);
        consent->setVisible(restart());
        consent->setEnabled(true);
        go->setText(msg(restart() ? "restart" : "prepare"));
        updateAction();
        flow.fit();
        if (isVisible() && restart())
            consent->setFocus(Qt::OtherFocusReason);
    }

    void proceed() {
        if (!flow.canLive() || !go->isEnabled() || go->isHidden() || running)
            return;
        if (restart() && !consent->isChecked())
            return;
        if (!restart() && flow.liveState != "offered")
            return;
        running = true;
        back->setEnabled(false);
        conditions->hide();
        go->setEnabled(false);
        consent->setEnabled(false);
        notice->hide();
        status->setText(msg(restart() ? "busy" : "preparing"));
        status->show();
        flow.fit();
        auto response = flow.client.call(
            "live",
            {{"restart", restart()}, {"confirmed", !restart() || consent->isChecked()}, {"lang", t.code}});
        if (response["event"] != "started")
            handle({{"state", "failed"}});
    }

public:
    explicit Live(Flow &f, std::function<void()> inspect) : Page(f.t), flow(f) {
        box = new QVBoxLayout(this);
        box->setContentsMargins(52, 48, 52, 32);
        title = label("", "title");
        box->addWidget(title);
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
        auto state = event["state"].toString(restart() ? "uncertain" : "failed");
        if (state == "ready" || event["can_restart"].toBool())
            flow.liveState = "ready";
        else if (state == "cancelled" || state == "blocked" || state == "failed")
            flow.liveState = "offered";
        else
            flow.liveState.clear();
        render(state);
    }
};
} // namespace view
