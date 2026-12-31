#pragma once

// The native school runs on the raster Qt backend, including the Live session.
// The model owns all commands, navigation and progress, just as on lesson pages.
#include <QAbstractButton>
#include <QBoxLayout>
#include <QFontDatabase>
#include <QGridLayout>
#include <QJsonArray>
#include <QJsonObject>
#include <QKeyEvent>
#include <QLabel>
#include <QPainter>
#include <QPainterPath>
#include <QProgressBar>
#include <QPushButton>
#include <QResizeEvent>
#include <QScrollArea>
#include <QScrollBar>
#include <QToolButton>
#include <functional>

namespace school {

inline QFont font(int size, QFont::Weight weight = QFont::Normal) {
    QFont f("Nunito");
    f.setPixelSize(size);
    f.setWeight(weight);
    return f;
}

inline QLabel *label(const QString &text, const QString &name) {
    auto *l = new QLabel;
    l->setObjectName(name);
    l->setTextFormat(Qt::PlainText);
    l->setText(text);
    l->setWordWrap(true);
    l->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    return l;
}

inline QProgressBar *meter() {
    auto *bar = new QProgressBar;
    bar->setTextVisible(false);
    bar->setFixedHeight(10);
    return bar;
}

// Local icons have no dependency on the desktop's emoji or icon theme.
inline void symbol(QPainter &p, const QString &key) {
    p.save();
    p.setPen(QPen(QColor("#ff8cbe"), 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p.setBrush(Qt::NoBrush);
    if (key == "update") {
        p.drawArc(QRectF(3, 3, 18, 18), 37 * 16, 300 * 16);
        p.drawPolyline(QPolygonF{{20, 2}, {20, 8}, {14, 8}});
    } else if (key == "drivers") {
        QPainterPath pad;
        pad.moveTo(6, 6);
        pad.cubicTo(1, 6, 0, 21, 4, 20);
        pad.lineTo(9, 15);
        pad.lineTo(15, 15);
        pad.lineTo(20, 20);
        pad.cubicTo(24, 21, 23, 6, 18, 6);
        pad.closeSubpath();
        p.drawPath(pad);
        p.drawLine(5, 11, 9, 11);
        p.drawLine(7, 9, 7, 13);
        p.drawPoint(16, 12);
        p.drawPoint(19, 10);
    } else if (key == "snapshots") {
        p.drawPolygon(QPolygonF{{2, 12}, {11, 5}, {11, 19}});
        p.drawPolygon(QPolygonF{{12, 12}, {21, 5}, {21, 19}});
    } else if (key == "firewall") {
        QPainterPath shield;
        shield.moveTo(12, 2);
        shield.lineTo(21, 6);
        shield.quadTo(21, 18, 12, 22);
        shield.quadTo(3, 18, 3, 6);
        shield.closeSubpath();
        p.drawPath(shield);
        p.drawPolyline(QPolygonF{{8, 12}, {11, 15}, {16, 9}});
    } else if (key == "discord") {
        p.drawRoundedRect(QRectF(2, 4, 20, 14), 6, 6);
        for (auto x : {7, 12, 17}) p.drawPoint(x, 11);
        p.drawLine(6, 21, 10, 18);
    } else {
        p.drawPolygon(QPolygonF{{1, 11}, {22, 3}, {18, 21}, {10, 15}, {17, 8}, {8, 14}});
    }
    p.restore();
}

class Tile final : public QAbstractButton {
    QJsonObject data;
    QPixmap portrait;

    int draw(QPainter *p, int w) const {
        const int edge = 18, line = qMax(60, w - edge * 2 - 5);
        const int wrap = Qt::TextWordWrap | Qt::AlignLeft | Qt::AlignTop;
        int y = 16;
        auto paragraph = [&](const QString &text, const QFont &f, QColor color, int gap) {
            const QFontMetrics metrics(f);
            const auto height = metrics.boundingRect(QRect(0, 0, line, 2000), wrap, text).height();
            if (p) {
                p->setPen(color);
                p->setFont(f);
                p->drawText(QRect(edge, y, line, height + 2), wrap, text);
            }
            y += height + gap;
        };
        if (data.contains("image")) {
            if (p && !portrait.isNull()) p->drawPixmap(edge, y + 78 - portrait.height(), portrait);
            y += 86;
        } else {
            if (p) {
                p->save();
                p->translate(edge, y);
                symbol(*p, data.value("key").toString());
                p->restore();
            }
            y += 33;
        }
        paragraph(data.value("title").toString(), school::font(17, QFont::ExtraBold), "#ffecec", 5);
        paragraph(data.value("description").toString(), school::font(14, QFont::Medium), "#d8bac4", 9);
        if (data.contains("progress")) {
            const int total = qMax(1, data.value("total").toInt());
            if (p) {
                p->setPen(Qt::NoPen);
                p->setBrush(QColor("#140c11"));
                p->drawRoundedRect(edge, y, line, 7, 3, 3);
                p->setBrush(QColor("#7ff0f0"));
                p->drawRoundedRect(edge, y, line * data.value("done").toInt() / total, 7, 3, 3);
            }
            y += 14;
            paragraph(data.value("progress").toString(), school::font(12, QFont::Bold), "#c8aab4", 0);
        }
        const QString command = data.value("command").toString();
        if (!command.isEmpty()) {
            auto f = QFontDatabase::systemFont(QFontDatabase::FixedFont);
            f.setPixelSize(12);
            const QFontMetrics metrics(f);
            if (p) {
                p->setFont(f);
                p->setBrush(QColor("#1e1218"));
                p->setPen(Qt::NoPen);
                const int width = qMin(line, metrics.horizontalAdvance(command) + 14);
                p->drawRoundedRect(edge, y, width, 23, 6, 6);
                p->setPen(QColor("#eed7e0"));
                p->drawText(QRect(edge + 7, y, width - 14, 23), Qt::AlignVCenter | Qt::AlignLeft,
                            metrics.elidedText(command, Qt::ElideRight, width - 14));
            }
            y += 23;
        }
        return y + 20;
    }

  public:
    explicit Tile(const QJsonObject &item) : data(item) {
        setAccessibleName(item.value("title").toString());
        setAccessibleDescription(item.value("description").toString());
        if (item.contains("image")) {
            const QPixmap src(item.value("image").toString());
            if (!src.isNull()) portrait = src.scaled(105, 78, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        }
        setToolTip(item.value("command").toString());
        setCursor(Qt::PointingHandCursor);
        setFocusPolicy(Qt::StrongFocus);
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
    }
    QSize sizeHint() const override { return {196, minimumHeight()}; }
    int contentHeight(int w) const { return draw(nullptr, w); }

  protected:
    void keyPressEvent(QKeyEvent *e) override {
        if (e->key() == Qt::Key_Return || e->key() == Qt::Key_Enter) click();
        else QAbstractButton::keyPressEvent(e);
    }
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QRectF box = QRectF(rect()).adjusted(2, 2, -6, -6);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor("#0e080b"));
        p.drawRoundedRect(box.translated(4, 4), 16, 16);
        if (isDown()) p.translate(3, 3);
        p.setPen(QPen(QColor(hasFocus() ? "#7ff0f0" : underMouse() ? "#ff8cbe" : "#0e080b"), 2.5));
        p.setBrush(QColor(underMouse() ? "#3a2430" : "#2a1a22"));
        p.drawRoundedRect(box, 16, 16);
        draw(&p, width());
    }
};

class Grid final : public QWidget {
    QGridLayout *grid = new QGridLayout(this);
    int columns = 0;
    QList<Tile *> tiles;

  public:
    Grid(const QJsonArray &items, const std::function<void(QJsonObject)> &go) {
        grid->setContentsMargins(0, 0, 0, 0);
        grid->setSpacing(12);
        for (const auto &value : items) {
            auto data = value.toObject();
            auto *card = new Tile(data);
            QObject::connect(card, &Tile::clicked, this, [go, data] { go(data); });
            tiles.append(card);
        }
    }

    void arrange(int w) {
        const int n = w >= 750 ? 3 : w >= 466 ? 2 : 1;
        if (columns != n) {
            for (auto *card : tiles) grid->removeWidget(card);
            for (int c = 0; c < 3; ++c) grid->setColumnStretch(c, c < n ? 1 : 0);
            for (int i = 0; i < tiles.size(); ++i) grid->addWidget(tiles[i], i / n, i % n);
            columns = n;
        }
        const int tileWidth = (w - (n - 1) * grid->spacing()) / n;
        for (auto *card : tiles) card->setMinimumHeight(card->contentHeight(tileWidth - 2));
    }
};

class Home final : public QWidget {
    QVBoxLayout *column = new QVBoxLayout(this);
    QPixmap original;
    QLabel *mascot = new QLabel;
    QLabel *title;
    QLabel *intro;
    QBoxLayout *row = new QBoxLayout(QBoxLayout::LeftToRight);
    QPushButton *next;
    QPushButton *keys;
    Grid *quick;
    Grid *levels;
    int previous = 0;

    void arrange(int w) {
        if (w == previous) return;
        previous = w;
        const int edge = w >= 800 ? 38 : w >= 555 ? 26 : 15;
        const int available = w - edge * 2;
        column->setContentsMargins(edge, edge, edge, edge);
        const int imageWidth = qBound(122, int(available * .30), 252);
        const bool show = available >= 490 && !original.isNull();
        mascot->setVisible(show);
        if (show) {
            mascot->setFixedWidth(imageWidth);
            mascot->setPixmap(original.scaled(imageWidth, 309, Qt::KeepAspectRatio, Qt::SmoothTransformation));
        }
        title->setFont(school::font(available >= 780 ? 37 : available >= 500 ? 31 : 26, QFont::ExtraBold));
        intro->setFont(school::font(available >= 750 ? 17 : 16, QFont::Medium));
        const int textWidth = available - (show ? imageWidth + 18 : 0);
        const bool stack = next->sizeHint().width() + keys->sizeHint().width() + 14 > textWidth;
        row->setDirection(stack ? QBoxLayout::TopToBottom : QBoxLayout::LeftToRight);
        quick->arrange(available);
        levels->arrange(available);
        column->invalidate();
    }

  protected:
    void resizeEvent(QResizeEvent *event) override {
        QWidget::resizeEvent(event);
        arrange(event->size().width());
    }

  public:
    Home(const QJsonObject &r, const std::function<void(int)> &action,
         const std::function<void(QString)> &page) {
        const auto h = r.value("home").toObject();
        auto text = [&](const char *id) { return h.value(id).toString(); };
        auto button = [&](const QString &caption, const QString &name, const QString &key) {
            auto *b = new QPushButton(caption);
            b->setCursor(Qt::PointingHandCursor);
            b->setObjectName(name);
            const int index = h.value(key).toInt(-1);
            connect(b, &QPushButton::clicked, this, [action, index] { action(index); });
            return b;
        };
        column->setSpacing(0);
        auto *hero = new QHBoxLayout;
        auto *copy = new QVBoxLayout;
        hero->setSpacing(18);
        copy->setSpacing(0);
        copy->addWidget(label("FURROS · " + r.value("title").toString().toUpper(), "eyebrow"));
        copy->addSpacing(7);
        title = label(text("title"), "homeHeading");
        copy->addWidget(title);
        copy->addSpacing(12);
        intro = label(text("intro"), "intro");
        copy->addWidget(intro);
        copy->addSpacing(19);
        row->setSpacing(10);
        next = button(text("next"), "primary", "nextAction");
        keys = button("⌨  " + text("keys"), "secondary", "keysAction");
        row->addWidget(next);
        row->addWidget(keys);
        copy->addLayout(row);
        copy->setAlignment(row, Qt::AlignLeft);
        hero->addLayout(copy, 1);
        const auto teachers = r.value("teachers").toArray();
        if (!teachers.isEmpty()) original.load(teachers.first().toObject().value("image").toString());
        mascot->setAlignment(Qt::AlignCenter);
        hero->addWidget(mascot, 0, Qt::AlignVCenter);
        column->addLayout(hero);
        column->addSpacing(29);
        column->addWidget(label(text("quickTitle"), "sectionHeading"));
        column->addSpacing(11);
        quick = new Grid(h.value("quick").toArray(), [action](QJsonObject v) {
            action(v.value("index").toInt(-1));
        });
        column->addWidget(quick);
        column->addSpacing(28);
        column->addWidget(label(text("levelsTitle"), "sectionHeading"));
        column->addSpacing(6);
        column->addWidget(label(text("levelsIntro"), "muted"));
        column->addSpacing(13);
        levels = new Grid(teachers, [page](QJsonObject v) { page(v.value("page").toString()); });
        column->addWidget(levels);
        column->addSpacing(24);
        column->addWidget(button(text("reset"), "reset", "resetAction"), 0, Qt::AlignLeft);
        column->addStretch();
        arrange(740);
    }
};

// A small copy of each original sprite, including the wider Pixie drawing.
inline QPixmap portrait(const QJsonObject &owner, int width, int height) {
    const QPixmap src(owner.value("image").toString());
    if (src.isNull()) return {};
    return src.scaled(width, height, Qt::KeepAspectRatio, Qt::SmoothTransformation);
}

inline QIcon badge(const QString &text, bool done) {
    QPixmap image(52, 52);
    image.fill(Qt::transparent);
    image.setDevicePixelRatio(2);
    QPainter p(&image);
    p.setRenderHint(QPainter::Antialiasing);
    p.setPen(Qt::NoPen);
    p.setBrush(QColor(done ? "#7ff0f0" : "#3a2430"));
    p.drawEllipse(0, 0, 26, 26);
    p.setPen(QColor(done ? "#0e080b" : "#ffecec"));
    p.setFont(school::font(12, QFont::Black));
    p.drawText(QRect(0, 0, 26, 26), Qt::AlignCenter, done ? QStringLiteral("✓") : text);
    return QIcon(image);
}

} // namespace school
