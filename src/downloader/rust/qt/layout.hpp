#pragma once
#include "theme.hpp"

namespace view {
inline void fitArea(QWidget *w, bool center) {
    if (w->isMaximized() || w->isFullScreen() || !w->screen())
        return;
    const auto area = w->screen()->availableGeometry(), frame = w->frameGeometry();
    int width = qMax(1, area.width() - qMax(0, frame.width() - w->width()));
    int height = qMax(1, area.height() - qMax(0, frame.height() - w->height()));
    w->setMinimumSize(qMin(350, width), qMin(270, height));
    w->resize(qMin(width, w->width()), qMin(height, w->height()));
    auto box = w->frameGeometry();
    if (center)
        box.moveCenter(area.center());
    auto x = qMax(area.left(), qMin(box.left(), area.right() - box.width() + 1));
    auto y = qMax(area.top(), qMin(box.top(), area.bottom() - box.height() + 1));
    if (w->pos() != QPoint(x, y))
        w->move(x, y);
}

inline QString wrapped(QWidget *w, const QString &text, int width) {
    const auto metrics = w->fontMetrics();
    QString line;
    QStringList lines;
    for (const auto &word : text.split(' ', Qt::SkipEmptyParts)) {
        const auto candidate = line.isEmpty() ? word : line + " " + word;
        if (!line.isEmpty() && metrics.horizontalAdvance(candidate) > width) {
            lines << line;
            line = word;
        } else
            line = candidate;
    }
    if (!line.isEmpty())
        lines << line;
    return lines.join('\n');
}

class Page : public QWidget {
    QList<QPair<QBoxLayout *, bool>> rows;
    QMargins original;
    bool stored = false;

protected:
    Language &t;

    void adapt(QBoxLayout *row, bool centered = false) { rows.append({row, centered}); }

public:
    explicit Page(Language &lang) : t(lang) { setFocusPolicy(Qt::StrongFocus); }

    virtual void enter() {}

    virtual void leave() {}

    virtual void fit(int w, int h) {
        auto l = layout();
        if (!l)
            return;
        if (!stored) {
            original = l->contentsMargins();
            stored = true;
        }
        auto margins = w < 820 || h < 540 ? QMargins(24, 24, 24, 22) : original;
        l->setContentsMargins(margins);
        int target = qMax(1, w - margins.right() - margins.left());
        for (const auto &[row, centered] : std::as_const(rows)) {
            QList<QWidget *> controls;
            int span = 0;
            for (int i = 0; i < row->count(); ++i) {
                auto c = row->itemAt(i)->widget();
                if (!c || c->isHidden())
                    continue;
                span += c->sizeHint().width() + (controls.isEmpty() ? 0 : row->spacing());
                controls << c;
            }
            bool vertical = span > target;
            auto direction = vertical ? QBoxLayout::TopToBottom : QBoxLayout::LeftToRight;
            if (row->direction() != direction)
                row->setDirection(direction);
            for (auto c : controls) {
                auto align =
                    vertical ? Qt::Alignment(centered ? Qt::AlignHCenter : Qt::AlignLeft) : Qt::Alignment{};
                if (auto i = row->indexOf(c); i >= 0 && row->itemAt(i)->alignment() != align)
                    row->setAlignment(c, align);
            }
        }
    }
};

class Frame final : public QScrollArea {
    Page *page;
    bool adjusting = false;

protected:
    void resizeEvent(QResizeEvent *event) override {
        QScrollArea::resizeEvent(event);
        fit();
    }

public:
    explicit Frame(Page *p) : page(p) {
        setFrameShape(QFrame::NoFrame);
        setObjectName("wizardScroll");
        setWidgetResizable(true);
        viewport()->setObjectName("wizardViewport");
        setStyleSheet(QString::fromUtf8(resource("scroll.qss")));
        setWidget(page);
        viewport()->setAutoFillBackground(false);
        page->setAutoFillBackground(false);
    }

    void reset() {
        horizontalScrollBar()->setValue(0);
        verticalScrollBar()->setValue(0);
    }

    void fit() {
        if (adjusting)
            return;
        QScopedValueRollback<bool> guard(adjusting, true);
        page->fit(qMax(1, viewport()->width() - 10), viewport()->height());
    }
};

class ChannelPicker final : public QComboBox {
public:
    ChannelPicker() {
        setObjectName("channel");
        auto options = new QListView;
        options->setObjectName("channelOptions");
        setView(options);
        setItemDelegate(new QStyledItemDelegate(options));
    }

protected:
    void paintEvent(QPaintEvent *e) override {
        QComboBox::paintEvent(e);
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(isEnabled() ? cyan : dim, 2.5, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        p.translate(width() - 19, height() / 2.);
        if (view()->isVisible())
            p.rotate(180);
        p.drawPolyline(QPolygonF{QPointF(-5, -2), QPointF(0, 3), QPointF(5, -2)});
    }
};
} // namespace view
