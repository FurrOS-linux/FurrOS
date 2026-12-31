// Qt owns all widgets. The controller handles the report and pending actions.
#include <QApplication>
#include <QClipboard>
#include <QCloseEvent>
#include <QDesktopServices>
#include <QEventLoop>
#include <QGridLayout>
#include <QInputDialog>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScreen>
#include <QTimer>
#include <QUrl>

class Report : public QWidget {
public:
    const QJsonObject labels;
    QPlainTextEdit *preview;
    QLabel *status;
    QList<QPushButton *> buttons;
    QEventLoop events;
    int action = 0;
    bool busy = true;

    QString label(const char *id) const { return labels.value(QLatin1String(id)).toString(); }

    Report(const char *data, bool issue)
        : labels(QJsonDocument::fromJson(data).object()) {
        setWindowTitle(label("title"));
        const QSize area = screen()->availableGeometry().size();
        const int maxWidth = qMax(300, area.width() - 24);
        resize(qMin(820, maxWidth), qMin(600, qMax(260, area.height() - 58)));
        auto *layout = new QVBoxLayout(this);
        auto *intro = new QLabel("<b style='font-size:18px'>🐾 " + label("title") +
                                 "</b><br>" + label("lead"));
        intro->setWordWrap(true);
        layout->addWidget(intro);
        preview = new QPlainTextEdit();
        preview->setReadOnly(true);
        preview->setFont(QFont("monospace", 9));
        layout->addWidget(preview, 1);
        status = new QLabel(QString::fromUtf8("…"));
        status->setTextFormat(Qt::PlainText);
        status->setWordWrap(true);
        status->setTextInteractionFlags(Qt::TextSelectableByMouse);
        status->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
        layout->addWidget(status);
        auto *row = new QGridLayout();
        const char *names[] = {"github", "link", "copy", "usb", "folder", "close"};
        for (int i = issue ? 0 : 1; i < 6; ++i) {
            auto *button = new QPushButton(label(names[i]));
            connect(button, &QPushButton::clicked, this, [this, i] {
                if (busy) return;
                if (i == 5) close();
                else { action = i + 1; events.quit(); }
            });
            button->setEnabled(i == 5);
            buttons.append(button);
        }
        int width = 0;
        for (auto *b : buttons) width = qMax(width, b->sizeHint().width());
        int cols = qBound(1, (this->width() - 18) / (width + 8), int(buttons.size()));
        if (cols >= 3 && cols < buttons.size()) cols = 3;
        for (int i = 0; i < buttons.size(); ++i)
            row->addWidget(buttons.at(i), i / cols, i % cols);
        layout->addLayout(row);
    }

    void closeEvent(QCloseEvent *event) override {
        if (busy) event->ignore();
        else {
            QWidget::closeEvent(event);
            action = -1;
            events.quit();
        }
    }
};

extern "C" int report_window(const char *data, bool issue, void (*run)(Report *)) {
    int argc = 1;
    char name[] = "furros-report-gui";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setQuitOnLastWindowClosed(false);
    Report view(data, issue);
    view.show();
    run(&view);
    return 0;
}

extern "C" int report_next(Report *view) {
    if (!view->isVisible()) return -1;
    view->action = 0;
    QTimer pulse;
    pulse.setSingleShot(true);
    QObject::connect(&pulse, &QTimer::timeout, &view->events, &QEventLoop::quit);
    if (view->busy) pulse.start(40);
    view->events.exec();
    return view->action;
}

extern "C" void report_status(Report *view, const char *text, bool busy, bool loaded) {
    view->busy = busy;
    view->status->setText(QString::fromUtf8(text));
    for (auto *b : view->buttons)
        if (b != view->buttons.last()) b->setEnabled(!busy && loaded);
}
extern "C" void report_preview(Report *view, const char *text) {
    view->preview->setPlainText(QString::fromUtf8(text));
}
extern "C" void report_clipboard(const char *text) {
    QApplication::clipboard()->setText(QString::fromUtf8(text));
}
extern "C" bool report_issue(const char *url) {
    return QDesktopServices::openUrl(QUrl(QString::fromUtf8(url)));
}
extern "C" bool report_confirm(Report *view) {
    return QMessageBox::question(view, view->windowTitle(), view->label("ask"),
                                 QMessageBox::Yes | QMessageBox::No,
                                 QMessageBox::No) == QMessageBox::Yes;
}
extern "C" int report_choose(Report *view, const char *json) {
    QStringList list;
    for (const auto &item : QJsonDocument::fromJson(json).array())
        list.append(item.toString());
    bool ok = false;
    auto selection = QInputDialog::getItem(view, view->windowTitle(), view->label("device"),
                                          list, 0, false, &ok);
    return ok ? list.indexOf(selection) : -1;
}
