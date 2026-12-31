#pragma once
#include <QtWidgets>
#include <algorithm>
#include <cmath>

namespace view {
inline const QColor bg("#1E1218"), surface("#2A1A22"), surface2("#3A2430"), text("#FFECEC"), dim("#C8AAB4"),
    cyan("#7FF0F0"), pink("#FF8CBE"), red("#E23A44"), maroon("#781C2C"), ok("#78E6A0"), warn("#FFBE5A"),
    ink("#0E080B"), cream("#FFF6F0"), lemon("#FFD84A");
constexpr double pi = 3.141592653589793;

inline QPixmap pix(const QString &name) {
    return QPixmap(":/furros/" + name);
}

inline QByteArray resource(const QString &name) {
    QFile file(":/furros/" + name);
    if (!file.open(QIODevice::ReadOnly))
        qFatal("Missing Qt resource");
    return file.readAll();
}

inline void theme(QApplication &app) {
    app.setStyle("Fusion");
    QFontDatabase::addApplicationFont(":/furros/Nunito.ttf");
    app.setFont(QFont("Nunito", 11));
    QPalette p;
    using P = QPalette;
    p.setColor(P::Window, surface);
    p.setColor(P::WindowText, text);
    p.setColor(P::Base, bg);
    p.setColor(P::AlternateBase, surface);
    p.setColor(P::Button, surface2);
    p.setColor(P::ButtonText, text);
    p.setColor(P::Text, text);
    p.setColor(P::PlaceholderText, dim);
    p.setColor(P::Highlight, cyan);
    p.setColor(P::HighlightedText, ink);
    p.setColor(P::Link, pink);
    p.setColor(P::LinkVisited, cyan);
    p.setColor(P::ToolTipBase, surface);
    p.setColor(P::ToolTipText, text);
    app.setPalette(p);
    app.setStyleSheet(QString::fromUtf8(resource("style.qss")));
    app.setWindowIcon(QIcon(pix("paw.png")));
}

struct Language {
    QJsonObject data = QJsonDocument::fromJson(resource("strings.json")).object();
    QJsonObject strings = data["strings"].toObject();
    QString code;

    Language() {
        auto lang = QLocale::system().name().left(2);
        code = QStringList{"ru", "en", "pl", "es", "de"}.contains(lang) ? lang : "en";
    }

    QString operator()(const QString &key, const QString &arg = {}, const QString &arg2 = {}) const {
        auto messages = strings.value(key).toObject();
        auto value = messages.value(code).toString(messages.value("en").toString(key));
        if (value.contains(QChar(0xd83d)) || value.contains(QChar(0xd83c))) {
            QFontMetrics metrics(QApplication::font());
            for (auto cp : {U'🐾', U'🎉', U'🍋'}) {
                if (!metrics.inFontUcs4(cp))
                    value.remove(" " + QString::fromUcs4(&cp, 1));
            }
        }
        return value.replace("{0}", arg).replace("{1}", arg2).replace("{1:02d}", arg2.rightJustified(2, '0'));
    }

    QString human(double value) const {
        QStringList units =
            code == "ru" ? QStringList{"Б", "КБ", "МБ", "ГБ"} : QStringList{"B", "KB", "MB", "GB"};
        int i = 0;
        while (i < 3 && value >= 1024) {
            value /= 1024;
            ++i;
        }
        return QString::number(value, 'f', i ? 1 : 0) + " " + units[i];
    }
};

inline bool confirmAction(QWidget *parent, const Language &t, const QString &title, const QString &body,
                          QMessageBox::StandardButton decline = QMessageBox::No) {
    QMessageBox box(QMessageBox::Question, title, body, QMessageBox::Yes | decline, parent);
    box.setTextFormat(Qt::PlainText);
    box.button(QMessageBox::Yes)->setText(t("yes"));
    box.button(decline)->setText(t(decline == QMessageBox::No ? "no" : "cancel"));
    box.setDefaultButton(decline);
    box.setEscapeButton(decline);
    return box.exec() == QMessageBox::Yes;
}

inline void message(QWidget *parent, const Language &t, const QString &title, const QString &body,
                    QMessageBox::Icon icon = QMessageBox::Information) {
    QMessageBox box(icon, title, body, QMessageBox::Ok, parent);
    box.setTextFormat(Qt::PlainText);
    box.button(QMessageBox::Ok)->setText(t("close"));
    box.exec();
}

inline QLabel *label(const QString &value, const QString &name = {}, bool wrap = true,
                     QWidget *parent = nullptr) {
    auto l = new QLabel(value, parent);
    l->setWordWrap(wrap);
    if (!name.isEmpty())
        l->setObjectName(name);
    return l;
}

inline QPushButton *button(const QString &value, const QString &id = {}) {
    auto *b = new QPushButton(value);
    if (!id.isEmpty())
        b->setObjectName(id);
    return b;
}

inline void shadow(QWidget *w, int d = 5) {
    auto effect = new QGraphicsDropShadowEffect(w);
    effect->setBlurRadius(0);
    effect->setColor(ink);
    effect->setOffset(d, d);
    w->setGraphicsEffect(effect);
}

inline QVariantAnimation *motion(QObject *parent, int duration, double end,
                                 const std::function<void(double)> &callback, bool repeat = false) {
    auto anim = new QVariantAnimation(parent);
    anim->setDuration(duration);
    anim->setStartValue(0.0);
    anim->setEndValue(end);
    if (repeat)
        anim->setLoopCount(-1);
    QObject::connect(anim, &QVariantAnimation::valueChanged, parent,
                     [callback](auto v) { callback(v.toDouble()); });
    return anim;
}

inline void glow(QWidget *w, QColor color = pink, bool pulse = true) {
    auto effect = new QGraphicsDropShadowEffect(w);
    effect->setColor(color);
    effect->setBlurRadius(30);
    effect->setOffset(0, 0);
    w->setGraphicsEffect(effect);
    if (!pulse)
        return;
    auto anim = motion(effect, 1100, 18, [effect](auto value) { effect->setBlurRadius(value); }, true);
    anim->setStartValue(18.0);
    anim->setKeyValueAt(0.5, 48.0);
    anim->setEasingCurve(QEasingCurve::InOutSine);

    // Pause effects when a wizard page is hidden.
    class Watch final : public QObject {
        QVariantAnimation *animation;

    public:
        Watch(QObject *parent, QVariantAnimation *a) : QObject(parent), animation(a) {}

        bool eventFilter(QObject *, QEvent *e) override {
            if (e->type() == QEvent::Show)
                animation->start();
            else if (e->type() == QEvent::Hide)
                animation->stop();
            return false;
        }
    };

    w->installEventFilter(new Watch(effect, anim));
    if (w->isVisible())
        anim->start();
}

inline void fadeIn(QWidget *w) {
    auto layer = new QGraphicsOpacityEffect(w);
    layer->setOpacity(0);
    w->setGraphicsEffect(layer);
    auto fade = new QPropertyAnimation(layer, "opacity", layer);
    fade->setDuration(380);
    fade->setStartValue(0.0);
    fade->setEndValue(1.0);
    QObject::connect(fade, &QPropertyAnimation::finished, layer, [w, layer] {
        QTimer::singleShot(0, layer, [w, layer] {
            if (w->graphicsEffect() == layer)
                w->setGraphicsEffect(nullptr);
        });
    });
    fade->start();
}
} // namespace view
