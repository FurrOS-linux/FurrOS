#pragma once
#include "interface.hpp"

namespace view {
inline QString repairText(const Flow &flow, const QString &key) {
    static const auto ui = QJsonDocument::fromJson(resource("furrboot.json")).object();
    const auto dictionary = ui.value(key).toObject(ui["1"].toObject());
    return dictionary.value(flow.t.code).toString(dictionary.value("en").toString());
}

inline void repairResult(QWidget *parent, Flow &flow, int code) {
    flow.repairBusy = false;
    parent->setEnabled(true);
    if (code != 10 && code != 1223)
        message(parent, flow.t, "FurrBoot", repairText(flow, QString::number(code)));
}

// Available even if the release service cannot be contacted. The separate
// elevated program asks again before changing a previously validated order.
inline QWidget *repairPanel(Flow &flow) {
    auto box = new QWidget;
    auto layout = new QVBoxLayout(box);
    layout->setContentsMargins(0, 8, 0, 0);
    auto hint = label(repairText(flow, "hint"), "dim");
    hint->setWordWrap(true);
    hint->setMaximumWidth(560);
    layout->addWidget(hint);
    auto check = button(repairText(flow, "button"));
    check->setObjectName("checkFurrBoot");
    layout->addWidget(check, 0, Qt::AlignLeft);
    QObject::connect(check, &QPushButton::clicked, box, [box, &flow] {
        if (flow.repairBusy || flow.demo() || !flow.options["windows"].toBool())
            return;
        auto parent = box->window();
        flow.repairBusy = true;
        if (!confirmAction(parent, flow.t, "FurrBoot", repairText(flow, "check"))) {
            flow.repairBusy = false;
            return;
        }
        parent->setEnabled(false);
        const auto event = flow.client.call("repair", {{"confirmed", true}, {"lang", flow.t.code}});
        if (event["event"] != "started")
            repairResult(parent, flow, 1);
    });
    if (!flow.options["windows"].toBool() || flow.demo())
        box->hide();
    return box;
}
} // namespace view
