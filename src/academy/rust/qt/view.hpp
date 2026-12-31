#pragma once
#include <QApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QScreen>
#include <QTimer>
#include <QWidget>

struct Callbacks {
    void *model;
    char *(*dispatch)(void *, const char *, const char *);
    void (*release)(char *);
    bool (*interrupted)();

    QJsonObject operator()(const char *kind, QJsonObject event = {}) const {
        const auto input = QJsonDocument(event).toJson(QJsonDocument::Compact);
        auto *raw = dispatch(model, kind, input.constData());
        const auto reply = QJsonDocument::fromJson(QByteArray(raw)).object();
        release(raw);
        return reply;
    }
    void listen(QApplication &app) const {
        auto *timer = new QTimer(&app);
        QObject::connect(timer, &QTimer::timeout, &app, [check = interrupted] {
            if (check()) QCoreApplication::exit(130);
        });
        timer->start(200);
    }
};
inline void fit(QWidget &win, int w, int h) {
    if (auto *screen = win.screen()) {
        auto area = screen->availableGeometry();
        w = qMin(w, qMax(320, area.width() - 24));
        h = qMin(h, qMax(240, area.height() - 52));
    }
    win.resize(w, h);
}
