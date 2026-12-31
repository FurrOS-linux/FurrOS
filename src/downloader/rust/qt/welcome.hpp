#pragma once
#include "layout.hpp"
#include "scene.hpp"

namespace view {
class Languages final : public Page {
    Actor *lapa;
    QList<QPushButton *> buttons;
    QSpacerItem *gap;

    bool room() const { return width() >= layout()->contentsMargins().left() + 320 + lapa->width() + 90; }

    QPoint resting() const { return {width() - lapa->width() - 70, height() - lapa->height() - 20}; }

public:
    Languages(Language &lang, std::function<void(QString)> choose) : Page(lang) {
        auto outer = new QVBoxLayout(this);
        outer->setContentsMargins(56, 70, 56, 40);
        auto brand = new QHBoxLayout;
        auto logo = new QLabel;
        logo->setPixmap(pix("paw.png").scaledToHeight(40, Qt::SmoothTransformation));
        brand->addWidget(logo);
        brand->addWidget(label("FurrOS", "title"), 1);
        outer->addLayout(brand);
        outer->addWidget(label(t.data["title"].toString(), "dim"));
        gap = new QSpacerItem(0, 30);
        outer->addItem(gap);
        for (const auto &item : t.data["languages"].toArray()) {
            auto row = item.toArray();
            QString code = row[0].toString();
            auto b = button(row[1].toString(), code == t.code ? "go" : "");
            b->setProperty("language", code);
            b->setMinimumWidth(320);
            buttons << b;
            b->setCursor(Qt::PointingHandCursor);
            b->setStyleSheet("font-size: 20px; padding: 12px 30px; text-align: left;");
            if (code != t.code)
                shadow(b, 4);
            connect(b, &QPushButton::clicked, this, [choose, code] { choose(code); });
            outer->addWidget(b, 0, Qt::AlignLeft);
            if (code == t.code)
                glow(b);
        }
        outer->addStretch();
        lapa = new Actor("lapa-wave-ny.png", 360, this);
    }

    void fit(int w, int h) override {
        Page::fit(w, h);
        if (h < 510)
            layout()->setContentsMargins(20, 10, 20, 12);
        gap->changeSize(0, h < 510 ? 8 : 30);
        for (auto b : buttons)
            b->setMinimumWidth(qBound(120, w - 48, 320));
        layout()->invalidate();
    }

    void enter() override {
        if (!room())
            return;
        auto end = resting();
        lapa->enter({width() + 20, end.y()}, end);
        QTimer::singleShot(900, lapa, [this] { lapa->hop(); });
    }

protected:
    void resizeEvent(QResizeEvent *) override {
        lapa->setVisible(room());
        lapa->place(resting());
    }
};

class Intro final : public Page {
    Actor *lapa, *pixie, *danyok;
    Bubble *speech;
    QPushButton *skip;
    QLabel *hint;
    QElapsedTimer last;
    QTimer ticker;
    int beat = -1;
    bool pending = false;
    std::function<void()> advance;

    Actor *speaker() const { return beat == 1 ? pixie : beat == 2 ? danyok : lapa; }

    void finish() {
        if (isVisible())
            advance();
    }

    QPoint location(Actor *a) const {
        int x = a == lapa    ? 70
                : a == pixie ? width() - a->width() - 50
                             : (70 + lapa->width() + width() - pixie->width() - 50) / 2 - a->width() / 2;
        x = qBound(0, x, qMax(0, width() - a->width()));
        int y = qMax(0, height() - a->height() - 34);
        return QPoint(x, y);
    }

    void positionSpeech() {
        speech->aim(speaker());
        if (speech->y() < 0 || speech->geometry().intersects(skip->geometry())) {
            speech->move(qMax(0, (width() - speech->width()) / 2), skip->geometry().bottom() + 6);
        }
        skip->raise();
    }

    void next() {
        if (pending || (last.isValid() && last.elapsed() < 350))
            return;
        last.start();
        if (speech->isTyping()) {
            speech->complete();
            return;
        }
        if (++beat >= 4) {
            finish();
            return;
        }
        if (beat == 0 || beat == 3)
            lapa->setImage(beat == 0 ? "lapa-wave-ny.png" : "lapa-heart-ny.png");
        auto a = speaker();
        auto end = location(a);
        if (a == lapa && a->isVisible()) {
            a->place(end);
            a->hop();
        } else if (a == danyok)
            a->enter({end.x(), height() + 20}, end);
        else
            a->enter({a == lapa ? -a->width() : width() + 40, end.y()}, end);
        speech->hide();
        pending = true;
        QTimer::singleShot(250, this, [this, a] {
            if (!isVisible() || !pending)
                return;
            speech->say(a,
                        t(a == lapa    ? "lapa"
                          : a == pixie ? "pixie"
                                       : "danyok"),
                        t("intro_" + QString::number(beat)),
                        a == lapa    ? pink
                        : a == pixie ? cyan
                                     : lemon);
            positionSpeech();
            pending = false;
        });
    }

public:
    Intro(Language &lang, std::function<void()> go) : Page(lang), advance(std::move(go)) {
        lapa = new Actor("lapa-wave-ny.png", 330, this);
        pixie = new Actor("pixie.png", 100, this, false, .23);
        danyok = new Actor("danyok.png", 250, this, true, .62);
        for (auto a : {lapa, pixie, danyok})
            a->hide();
        speech = new Bubble(this, 400);
        skip = button(t("skip"), "skip");
        skip->setParent(this);
        connect(skip, &QPushButton::clicked, this, [this] { finish(); });
        hint = label(t("continue"), "dim", false, this);
        hint->setStyleSheet("color:#C8AAB4;font-size:13px;");
        connect(&ticker, &QTimer::timeout, this,
                [this] { hint->setVisible(!pending && !speech->isTyping()); });
    }

    void enter() override {
        beat = -1;
        pending = false;
        last.invalidate();
        ticker.start(100);
        next();
    }

    void leave() override {
        pending = false;
        ticker.stop();
        for (auto a : {lapa, pixie, danyok})
            a->hide();
        speech->hide();
    }

protected:
    void resizeEvent(QResizeEvent *) override {
        skip->adjustSize();
        skip->move(width() - skip->width() - 24, 20);
        hint->adjustSize();
        hint->move((width() - hint->width()) / 2, height() - 34);
        for (auto a : {lapa, pixie, danyok})
            if (!a->isHidden())
                a->place(location(a));
        if (!speech->isHidden())
            positionSpeech();
    }

    void keyPressEvent(QKeyEvent *event) override {
        switch (event->key()) {
        case Qt::Key_Return:
        case Qt::Key_Enter:
        case Qt::Key_Space:
            next();
            break;
        case Qt::Key_Escape:
            finish();
            break;
        default:
            Page::keyPressEvent(event);
            break;
        }
    }

    void mousePressEvent(QMouseEvent *) override { next(); }

    void mouseDoubleClickEvent(QMouseEvent *) override {}
};
} // namespace view
