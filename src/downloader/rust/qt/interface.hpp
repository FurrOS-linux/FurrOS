#pragma once
#include "scene.hpp"
#include "layout.hpp"

namespace view {
using Send = char *(*)(void *, const char *);
using Release = void (*)(char *);

class Client final {
    void *state;
    Send send;
    Release release;

public:
    Client(void *ctx, Send s, Release r) : state(ctx), send(s), release(r) {}

    QJsonObject call(const QString &operation, QJsonObject args = {}) const {
        args["op"] = operation;
        const auto request = QJsonDocument(args).toJson(QJsonDocument::Compact);
        auto data = send(state, request.constData());
        if (!data)
            return {{"event", "error"}, {"task", "request"}};
        QByteArray response(data);
        release(data);
        if (response == "null")
            return {};
        return QJsonDocument::fromJson(response).object();
    }
};

struct Flow {
    Language &t;
    const QJsonObject &options;
    const Client &client;
    std::function<void(const QString &)> display;
    std::function<void(const QJsonObject &)> notify;
    std::function<void()> fit;
    QJsonObject image, edition;
    bool written = false;
    QString liveState;
    bool repairBusy = false, updateBusy = false;

    bool canLive() const {
        return verified() && !written && options["windows"].toBool() && (liveState == "offered" || liveState == "ready");
    }

    QString liveMessage(const QString &key) const {
        static const auto ui = QJsonDocument::fromJson(resource("live.json")).object();
        auto message = ui[key].toObject()[t.code].toString(key);
        if (key == "stage" && options["full_kit"].toBool())
            message.replace("C:\\FurrOS", "C:\\FurrOS-Beta5");
        return message;
    }

    bool demo() const { return options["demo"].toBool(); }

    bool verified() const {
        return !demo() && image["verified"].toBool() && !image["sha256"].toString().isEmpty();
    }

    void action(const QString &op, QJsonObject args = {}) const {
        const auto event = client.call(op, args);
        if (!event.isEmpty())
            notify(event);
    }

    void close() const { QApplication::closeAllWindows(); }
};

inline void copyText(QPushButton *btn, const QString &value, const Language &t) {
    QApplication::clipboard()->setText(value);
    btn->setText(t("copied"));
    QTimer::singleShot(1500, btn, [btn, message = t("copy")] { btn->setText(message); });
}

inline QWidget *card() {
    auto box = new QWidget;
    box->setAttribute(Qt::WA_StyledBackground);
    box->setObjectName("card");
    shadow(box);
    return box;
}

class EditionCheck final : public QCheckBox {
public:
    explicit EditionCheck(const QString &text) : QCheckBox(text) {}

protected:
    void paintEvent(QPaintEvent *e) override {
        QCheckBox::paintEvent(e);
        if (!isChecked())
            return;
        QStyleOptionButton opts;
        initStyleOption(&opts);
        const auto r = style()->subElementRect(QStyle::SE_CheckBoxIndicator, &opts, this);
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(ink, 2.7, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        p.translate(r.topLeft());
        p.scale(r.width() / 20., r.height() / 20.);
        p.drawPolyline(QPolygonF{{4, 10}, {9, 15}, {16, 5}});
    }
};

} // namespace view
