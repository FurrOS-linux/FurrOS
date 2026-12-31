#pragma once
#include "interface.hpp"
#include "result.hpp"

namespace view {
class Usb final : public Page {
    Flow &flow;
    QVBoxLayout *list;
    Actor *lapa;
    QPushButton *refresh, *copy, *go;
    QLabel *status, *scanStatus, *capacity;
    QCheckBox *sure;
    QJsonArray devices;
    QList<QPushButton *> buttons;
    QString details;
    int chosen = -1;
    qint64 serial = 0;
    bool scanning = false;

    void fill() {
        if (scanning)
            return;
        scanning = true;
        clear();
        scanStatus->clear();
        scanStatus->hide();
        sure->setChecked(false);
        refresh->setEnabled(false);
        sync();
        flow.action("disks");
    }

    void clear() {
        while (auto item = list->takeAt(0)) {
            if (auto w = item->widget()) {
                w->hide();
                w->deleteLater();
            }
            delete item;
        }
        buttons.clear();
        devices = {};
        chosen = -1;
        serial = 0;
    }

    void pick(int index) {
        if (index != chosen)
            sure->setChecked(false);
        for (int i = 0; i < buttons.size(); ++i)
            buttons[i]->setChecked(i == index);
        chosen = index;
        sync();
        flow.fit();
    }

    void sync() {
        auto size = flow.edition["size"].toInteger();
        QString warning;
        if (chosen >= 0) {
            auto d = devices.at(chosen).toObject();
            if (d["sector"].toInteger() != 512)
                warning = t("sector");
            else if (d["size"].toInteger() < size)
                warning = t("small");
        }
        capacity->setText(warning);
        capacity->setVisible(!warning.isEmpty());
        sure->setEnabled(chosen >= 0 && size > 0 && warning.isEmpty() && flow.verified() && !scanning);
        go->setEnabled(sure->isEnabled() && sure->isChecked());
    }

    void write() {
        if (!go->isEnabled() || chosen < 0 || !flow.verified())
            return;
        auto index = chosen;
        chosen = -1;
        sure->setChecked(false);
        sync();
        flow.action("write", {{"serial", serial}, {"index", index}, {"confirmed", true}, {"lang", t.code}});
    }

public:
    explicit Usb(Flow &f) : Page(f.t), flow(f) {
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 44, 56, 30);
        outer->addWidget(label(t("write_usb"), "title"));
        outer->addWidget(label(t("only_usb"), "dim"));
        outer->addSpacing(12);
        auto body = new QHBoxLayout;
        body->setSpacing(28);
        auto controls = new QVBoxLayout;
        body->addLayout(controls, 1);
        lapa = new Actor("lapa-grr.png", 200, this);
        body->addWidget(lapa, 0, Qt::AlignTop);
        outer->addLayout(body, 1);
        list = new QVBoxLayout;
        controls->addLayout(list);
        refresh = button(t("refresh"));
        controls->addWidget(refresh, 0, Qt::AlignLeft);
        connect(refresh, &QPushButton::clicked, this, &Usb::fill);
        status = label("", "dim");
        status->setTextFormat(Qt::PlainText);
        controls->addWidget(status);
        copy = button(t("copy"));
        controls->addWidget(copy, 0, Qt::AlignLeft);
        connect(copy, &QPushButton::clicked, this, [this] { copyText(copy, details, t); });
        scanStatus = label("", "dim");
        scanStatus->setTextFormat(Qt::PlainText);
        controls->addWidget(scanStatus);
        capacity = label("", "dim");
        controls->addWidget(capacity);
        controls->addSpacing(12);
        sure = new QCheckBox(t("confirm"));
        sure->setAccessibleName(t("confirm"));
        connect(sure, &QCheckBox::toggled, this, &Usb::sync);
        controls->addWidget(sure);
        controls->addStretch();
        auto row = new QHBoxLayout;
        auto back = button(t("back"));
        connect(back, &QPushButton::clicked, this, [this] { flow.display("done"); });
        go = button(t("write"), "go");
        connect(go, &QPushButton::clicked, this, &Usb::write);
        row->addWidget(back);
        row->addStretch();
        row->addWidget(go);
        outer->addLayout(row);
        adapt(row);
        error({});
    }

    void error(const QJsonObject &event) {
        status->setText(event["message"].toString());
        status->setVisible(!event.isEmpty());
        details = event.isEmpty() ? QString() : diagnostics(flow, event);
        copy->setVisible(!details.isEmpty());
        copy->setText(t("copy"));
    }

    void enter() override {
        fill();
        lapa->shake();
    }

    void leave() override {
        error({});
        sure->setChecked(false);
    }

    void fit(int w, int h) override {
        Page::fit(w, h);
        if (h < 500)
            layout()->setContentsMargins(20, 10, 20, 12);
        bool art = w >= 820 && h >= 450;
        lapa->setVisible(art);
        auto margins = layout()->contentsMargins();
        int available = w - margins.right() - margins.left() - (art ? lapa->width() + 28 : 0);
        sure->setText(wrapped(sure, t("confirm"), qMax(120, available - 35)));
        for (int i = 0; i < buttons.size(); ++i) {
            auto b = buttons.at(i);
            b->setText(wrapped(b, b->accessibleName(), qMax(120, available - 60)).replace("&", "&&"));
        }
    }

    void scanned(const QJsonObject &event) {
        scanning = false;
        refresh->setEnabled(true);
        if (event["event"] == "error") {
            scanStatus->setText(event["message"].toString());
            scanStatus->show();
            flow.fit();
            return;
        }
        clear();
        sure->setChecked(false);
        serial = event["serial"].toInteger();
        devices = event["devices"].toArray();
        if (devices.isEmpty())
            list->addWidget(label(t("empty"), "dim"));
        for (int i = 0; i < devices.size(); ++i) {
            auto d = devices.at(i).toObject();
            auto model = d["model"].toString().simplified();
            if (model.isEmpty())
                model = "USB";
            auto text = model + " — " + t.human(d["size"].toDouble()) + "  (" + d["path"].toString() + ")";
            auto b = button(text);
            b->setAccessibleName(text);
            b->setCheckable(true);
            connect(b, &QPushButton::clicked, this, [this, i] { pick(i); });
            buttons << b;
            list->addWidget(b);
        }
        sync();
        flow.fit();
        layout()->activate();
        updateGeometry();
    }
};
} // namespace view
