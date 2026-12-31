#pragma once
#include "scene.hpp"

namespace view {
class Animated : public QWidget {
protected:
    QTimer clock;
    double elapsed = 0;

    virtual void advance() {}

    explicit Animated(QWidget *parent = nullptr) : QWidget(parent) {
        connect(&clock, &QTimer::timeout, this, [this] {
            elapsed += .016;
            advance();
            update();
        });
    }

    void showEvent(QShowEvent *) override { clock.start(16); }

    void hideEvent(QHideEvent *) override { clock.stop(); }
};

inline void shine(QPainter &p, const QRectF &bounds, const QPainterPath &clip, const QColor &accent,
                  double tilt = 0) {
    p.save();
    p.setClipPath(clip);
    auto transparent = accent;
    transparent.setAlpha(0);
    QLinearGradient g(bounds.left(), bounds.top(), bounds.right(), bounds.top() + tilt);
    g.setColorAt(0, transparent);
    g.setColorAt(.5, accent);
    g.setColorAt(1, transparent);
    p.fillRect(tilt ? clip.boundingRect() : bounds, g);
    p.restore();
}

class PawBar final : public Animated {
    double value = 0, shown = 0;
    bool waiting = false;
    QPixmap paw = pix("paw.png");

protected:
    void advance() override { shown += (value - shown) * .12; }

    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QRectF track(19, 34, qMax(1, width() - 38), 22);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor(0, 0, 0, 90));
        p.drawRoundedRect(track, 11, 11);
        QPainterPath clip;
        if (waiting) {
            clip.addRoundedRect(track, 11, 11);
            double x = track.left() + (std::fmod(elapsed * .6, 1.3) - .3) * track.width();
            shine(p, {x, track.top(), track.width() * .3, track.height()}, clip, cyan);
            return;
        }
        auto fw = track.width() * shown;
        if (fw > 1) {
            QRectF fill(track.left(), track.top(), qMax(fw, 22.), track.height());
            QLinearGradient g(track.left(), 0, track.right(), 0);
            g.setColorAt(0, pink);
            g.setColorAt(1, cyan);
            p.setBrush(g);
            p.drawRoundedRect(fill, 11, 11);
            clip.addRoundedRect(fill, 11, 11);
            double x = fill.left() + std::fmod(elapsed * 160, fill.width() + 120) - 60;
            shine(p, {x, fill.top(), 60, fill.height()}, clip, QColor(255, 255, 255, 110));
            p.setOpacity(.55);
            for (int i = 0, x = 33; x < 19 + fw - 30; ++i, x += 46)
                p.drawPixmap(QRect(x, 34 + (i % 2 ? 3 : 9), 12, 12), paw);
            p.setOpacity(1);
        }
        double hop = value > 0 && value < 1 ? std::abs(std::sin(elapsed * 9)) * 10 : 0;
        p.drawPixmap(QRectF(track.left() + fw - 18, 12 - hop, 36, 36), paw, QRectF(paw.rect()));
    }

public:
    PawBar() { setFixedHeight(64); }

    void setValue(double pct) {
        waiting = false;
        value = qBound(0., pct, 1.);
        if (value == 0)
            shown = 0;
    }

    void busy() { waiting = true; }
};

class DiscMerge final : public Animated {
    static constexpr int radius = 72;
    QPixmap disc{2 * radius + 4, 2 * radius + 4};
    double fraction = 0;

    struct Spark {
        double x, y, vx, vy, life;
        QColor color;
    };

    QList<Spark> sparks;

public:
    explicit DiscMerge(QWidget *parent) : Animated(parent) {
        setFixedSize(300, 200);
        disc.fill(Qt::transparent);
        QPainter p(&disc);
        p.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
        const QPointF c(disc.width() / 2., disc.height() / 2.);
        QConicalGradient g(c, 35);
        const QColor colors[] = {QColor("#DDE6F0"), cyan, QColor("#F4F7FB"), pink};
        for (int i = 0; i < 9; ++i)
            g.setColorAt(i / 8., colors[i % 4]);
        p.setPen(QPen(QColor("#FFF6F8"), 2.5));
        p.setBrush(g);
        p.drawEllipse(c, radius, radius);
        p.setBrush(Qt::NoBrush);
        p.setPen(QPen(QColor(255, 255, 255, 45)));
        for (int i = 0; i < 6; ++i) {
            auto r = radius * (.55 + i * .07);
            p.drawEllipse(c, r, r);
        }
        p.setPen(QPen(pink, 3));
        p.setBrush(maroon);
        p.drawEllipse(c, radius * .48, radius * .48);
        auto paw = pix("paw.png");
        double s = radius * .62;
        p.drawPixmap(QRectF(c.x() - s / 2, c.y() - s / 2 - 2, s, s), paw, QRectF(paw.rect()));
    }

    void setValue(double pct) {
        if (pct > fraction && pct < 1) {
            const QColor colors[] = {cyan, pink, Qt::white};
            for (int i = 0; i < 3; ++i)
                sparks.append(
                    {0, uniform(-radius, radius), uniform(-2.5, 2.5), uniform(-2, 2), 1, colors[i]});
        }
        fraction = pct;
    }

protected:
    void advance() override {
        for (auto &s : sparks) {
            s.x += s.vx;
            s.y += s.vy;
            s.life -= .04;
        }
        sparks.removeIf([](const Spark &s) { return s.life <= 0; });
    }

    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
        auto half = disc.width() / 2.;
        QPointF c(width() / 2., height() / 2.);
        double gap = (1 - fraction) * 58, wob = std::sin(elapsed * 5) * 2.5 * (1 - fraction);
        bool whole = fraction >= .999;
        if (whole) {
            auto glow = .5 + .5 * std::sin(elapsed * 5);
            for (int i = 0; i < 3; ++i) {
                p.setPen(QPen(QColor(127, 240, 240, int(70 * glow / (i + 1))), 8 - 2 * i));
                p.drawEllipse(c, radius + 6 + i * 5, radius + 6 + i * 5);
            }
        }
        for (int i = 0; i < 2; ++i) {
            QRectF src(i * half, 0, half, disc.height());
            p.drawPixmap(src.translated(c.x() - half + (i ? gap : -gap), c.y() - half + (i ? -wob : wob)),
                         disc, src);
        }
        if (whole) {
            QPainterPath clip;
            clip.addEllipse(c, radius, radius);
            double x = c.x() - radius * 1.6 + std::fmod(elapsed * .8, 1.6) * radius * 2;
            shine(p, QRectF(x - 30, c.y() - radius, 60, 2 * radius), clip, QColor(255, 255, 255, 190),
                  2 * radius);
        }
        p.setPen(Qt::NoPen);
        for (auto &s : sparks) {
            p.setOpacity(s.life);
            p.setBrush(s.color);
            p.drawEllipse(c + QPointF(s.x, s.y), 3 * s.life, 3 * s.life);
        }
    }
};

class Confetti final : public Animated {
    struct Mark {
        double x, y, vx, vy, r, vr, s, life;
        QColor color;
        int kind;
    };

    QList<Mark> marks;
    QPixmap paw = pix("paw.png");

protected:
    void advance() override {
        for (auto &m : marks) {
            m.x += m.vx;
            m.y += m.vy;
            m.vy += .35;
            m.vx *= .99;
            m.r += m.vr;
            m.life -= .007;
        }
        marks.removeIf([this](const Mark &m) { return m.life <= 0 || m.y >= height() + 40; });
        if (marks.isEmpty())
            hide();
    }

    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        for (auto &m : marks) {
            p.save();
            p.setOpacity(m.life);
            p.translate(m.x, m.y);
            p.rotate(m.r);
            auto s = m.s;
            if (m.kind == 0)
                p.drawPixmap(QRectF(-s / 2, -s / 2, s, s), paw, QRectF(paw.rect()));
            else if (m.kind == 1) {
                QPainterPath heart;
                heart.moveTo(0, s * .3);
                heart.cubicTo(-s * .6, -s * .2, -s * .2, -s * .6, 0, -s * .2);
                heart.cubicTo(s * .2, -s * .6, s * .6, -s * .2, 0, s * .3);
                p.fillPath(heart, m.color);
            } else {
                p.setPen(Qt::NoPen);
                p.setBrush(m.color);
                p.drawRoundedRect(QRectF(-s / 2, -s / 4, s, s / 2), 3, 3);
            }
            p.restore();
        }
    }

public:
    explicit Confetti(QWidget *parent) : Animated(parent) {
        setAttribute(Qt::WA_TransparentForMouseEvents);
        hide();
    }

    void burst() {
        marks.clear();
        const QColor colors[] = {pink, cyan, red, warn, ok, Qt::white};
        for (int i = 0; i < 90; ++i) {
            marks.append({width() / 2. + uniform(-60, 60), height() * .45, uniform(-9, 9), uniform(-15, -5),
                          uniform(0, 360), uniform(-9, 9), uniform(10, 22), 1,
                          colors[QRandomGenerator::global()->bounded(6)],
                          QRandomGenerator::global()->bounded(4)});
        }
        show();
        raise();
    }
};
} // namespace view
