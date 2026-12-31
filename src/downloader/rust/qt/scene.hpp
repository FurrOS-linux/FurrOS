#pragma once
#include "theme.hpp"

namespace view {
inline double uniform(double low, double high) {
    return low + (high - low) * QRandomGenerator::global()->generateDouble();
}

class Backdrop final : public QWidget {
    struct Particle {
        double x, y, size, speed, rotation, spin, alpha;
        bool heart;
    };

    QPixmap paw = pix("paw.png");
    QList<Particle> marks;
    QTimer clock;
    double elapsed = 0;

    Particle particle(bool initial) const {
        return {uniform(0, 1),       initial ? uniform(0, 1) : 1.0 + 30.0 / qMax(height(), 1),
                uniform(14, 34),     uniform(0.25, 0.9),
                uniform(0, 360),     uniform(-0.6, 0.6),
                uniform(0.05, 0.16), uniform(0, 1) < 0.3};
    }

    void tick() {
        elapsed += .033;
        const double w = qMax(1, width()), h = qMax(1, height());
        int index = 0;
        for (auto &m : marks) {
            m.y -= m.speed / h;
            m.x += std::sin(elapsed + index++) * 0.25 / w;
            m.rotation += m.spin;
            if (m.y < -40 / h)
                m = particle(false);
        }
        update();
    }

protected:
    void resizeEvent(QResizeEvent *) override {
        int count = qBound(26, qRound(26.0 * width() * height() / (960 * 640)), 80);
        while (marks.size() > count)
            marks.removeLast();
        while (marks.size() < count)
            marks.append(particle(true));
    }

    void showEvent(QShowEvent *) override { clock.start(33); }

    void hideEvent(QHideEvent *) override { clock.stop(); }

    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QLinearGradient g(0, 0, 0, height());
        g.setColorAt(0, QColor("#2B1620"));
        g.setColorAt(1, bg);
        p.fillRect(rect(), g);
        p.save();
        p.setPen(Qt::NoPen);
        p.setBrush(QColor(120, 28, 44, 34));
        p.translate(-std::fmod(elapsed * 12, 120), 0);
        p.shear(-.6, 0);
        for (int x = -200; x < width() + 800; x += 120)
            p.drawRect(QRectF(x, 0, 52, height()));
        p.restore();
        for (const auto &m : marks) {
            p.save();
            p.setOpacity(m.alpha);
            p.translate(m.x * width(), m.y * height());
            p.rotate(m.rotation);
            const auto s = m.size;
            if (m.heart) {
                QPainterPath heart;
                heart.moveTo(0, s * .3);
                heart.cubicTo(-s * .6, -s * .2, -s * .2, -s * .6, 0, -s * .2);
                heart.cubicTo(s * .2, -s * .6, s * .6, -s * .2, 0, s * .3);
                p.fillPath(heart, pink);
            } else {
                p.drawPixmap(QRectF(-s / 2, -s / 2, s, s), paw, QRectF(paw.rect()));
            }
            p.restore();
        }
    }

public:
    explicit Backdrop(QWidget *parent) : QWidget(parent) {
        setAttribute(Qt::WA_TransparentForMouseEvents);
        connect(&clock, &QTimer::timeout, this, [this] { tick(); });
    }
};

class Actor final : public QWidget {
    int target;
    bool flip;
    double headX, bob = 0, jump = 0, jitter = 0;
    QPixmap art;
    QVariantAnimation *idle;
    QPointer<QPropertyAnimation> slide;

    void stopSlide() {
        if (slide) {
            slide->stop();
            slide->deleteLater();
            slide = nullptr;
        }
    }

protected:
    void showEvent(QShowEvent *) override { idle->start(); }

    void hideEvent(QHideEvent *) override {
        idle->stop();
        stopSlide();
    }

    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::SmoothPixmapTransform);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor(0, 0, 0, 60));
        auto w = width() * (.55 - (jump + qMax(bob, 0.0)) / 200);
        p.drawEllipse(QRectF((width() - w) / 2, height() - 22, w, 14));
        p.drawPixmap(int(jitter), int(18 - jump - bob), art);
    }

public:
    QPoint home;

    Actor(const QString &name, int h, QWidget *parent, bool flip = false, double hx = 0.5)
        : QWidget(parent), target(h), flip(flip), headX(flip ? 1 - hx : hx) {
        setAttribute(Qt::WA_TransparentForMouseEvents);
        setImage(name);
        idle = motion(
            this, 2600, 2 * pi,
            [this](double v) {
                bob = std::sin(v) * 5;
                update();
            },
            true);
    }

    void setImage(const QString &name) {
        art = pix(name).scaledToHeight(target, Qt::SmoothTransformation);
        if (flip)
            art = art.transformed(QTransform().scale(-1, 1));
        setFixedSize(art.width(), art.height() + 30);
        update();
    }

    void hop(int h = 34, int ms = 420) {
        motion(this, ms, pi, [this, h](double v) {
            jump = std::sin(v) * h;
            update();
        })->start(QAbstractAnimation::DeleteWhenStopped);
    }

    void shake() {
        motion(this, 520, 6 * pi, [this](double v) {
            jitter = std::sin(v) * 9 * (1 - v / (6 * pi));
            update();
        })->start(QAbstractAnimation::DeleteWhenStopped);
    }

    void place(QPoint point) {
        stopSlide();
        home = point;
        move(home);
    }

    QPoint head() const { return home + QPoint(int(width() * headX), 18); }

    void enter(QPoint start, QPoint end, int ms = 700, int delay = 0) {
        stopSlide();
        home = end;
        move(start);
        show();
        auto a = new QPropertyAnimation(this, "pos", this);
        a->setDuration(ms);
        a->setStartValue(start);
        a->setEndValue(end);
        a->setEasingCurve(QEasingCurve::OutBack);
        slide = a;
        if (delay)
            QTimer::singleShot(delay, a, [this, a] {
                if (slide == a && isVisible())
                    a->start(QAbstractAnimation::DeleteWhenStopped);
            });
        else
            a->start(QAbstractAnimation::DeleteWhenStopped);
    }
};

class Bubble final : public QWidget {
    int tailX, shown = 0;
    QString full;
    QLabel *body = new QLabel(this), *tag = new QLabel(this);
    QColor voice = pink;
    QTimer typing;
    static constexpr int shadowWidth = 5, tail = 22;

protected:
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QRectF r(3, 11, width() - 6 - shadowWidth, height() - 14 - shadowWidth - tail);
        QPainterPath outline, point;
        outline.addRoundedRect(r, 18, 18);
        point.moveTo(tailX - 15, r.bottom() - 4);
        point.lineTo(tailX, r.bottom() + tail);
        point.lineTo(tailX + 15, r.bottom() - 4);
        point.closeSubpath();
        outline = outline.united(point);
        p.fillPath(outline.translated(shadowWidth, shadowWidth), ink);
        p.setPen(QPen(ink, 3));
        p.setBrush(cream);
        p.drawPath(outline);
        p.setPen(Qt::NoPen);
        p.setBrush(voice);
        p.drawRoundedRect(QRectF(r.left() + 6, r.top() + 22, 5, qMax(8.0, r.height() - 34)), 2, 2);
    }

    void hideEvent(QHideEvent *) override { typing.stop(); }

public:
    const int preferred;

    explicit Bubble(QWidget *parent, int w = 380) : QWidget(parent), tailX(w / 2), preferred(w) {
        setFixedWidth(w);
        body->setWordWrap(true);
        body->setStyleSheet("font-size: 17px; font-weight: 700; color: #1E1218;");
        body->setTextFormat(Qt::PlainText);
        connect(&typing, &QTimer::timeout, this, [this] {
            shown += 2;
            if (shown < full.size() && full[shown].isLowSurrogate())
                ++shown;
            body->setText(full.left(shown));
            if (shown >= full.size())
                typing.stop();
        });
        hide();
    }

    void aim(const Actor *actor) {
        auto pt = actor->head();
        int x = qMin(qMax(pt.x() - width() / 2, 14), parentWidget()->width() - width() - 14);
        tailX = qBound(34, pt.x() - x, width() - 34 - shadowWidth);
        move(x, pt.y() - height() + 4);
        update();
    }

    void say(const Actor *actor, const QString &who, const QString &value, const QColor &accent = pink) {
        hide();
        setFixedWidth(qMin(preferred, qMax(180, parentWidget()->width() - 24)));
        voice = accent;
        tag->setText(who.toUpper());
        tag->setStyleSheet("font-size: 12px; font-weight: 900; color: #0E080B; background: " + voice.name() +
                           "; border: 2px solid #0E080B; border-radius: 9px; padding: 1px 10px;");
        tag->adjustSize();
        full = value;
        shown = 0;
        body->setFixedWidth(width() - 52 - shadowWidth);
        body->setText(full);
        body->adjustSize();
        setFixedHeight(body->height() + 58 + tail + shadowWidth);
        tag->move(20, 0);
        body->move(24, 30);
        body->clear();
        aim(actor);
        typing.start(16);
        raise();
        show();
        auto opacity = new QGraphicsOpacityEffect(this);
        setGraphicsEffect(opacity);
        auto fade = new QPropertyAnimation(opacity, "opacity", opacity);
        fade->setStartValue(0.0);
        fade->setEndValue(1.0);
        fade->setDuration(250);
        fade->start();
    }

    bool isTyping() const { return typing.isActive(); }

    void complete() {
        typing.stop();
        body->setText(full);
    }
};
} // namespace view
