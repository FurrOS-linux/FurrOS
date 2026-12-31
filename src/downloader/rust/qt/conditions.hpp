#pragma once
#include "interface.hpp"

namespace view {
inline QJsonObject conditionText(const Flow &f) {
    auto texts = f.options["preflight"].toObject();
    return texts.value(f.t.code).toObject(texts.value("en").toObject());
}

class Conditions final : public QDialog {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Flow &flow;
    QJsonObject words;
    QTextBrowser *detail;
    QLabel *boundary, *summary;
    QPushButton *retry;
    qint64 sizeBytes = 0, checkedSize = 0;
    bool running = false, closing = false;

    QString t(const QString &key) const { return words.value(key).toString(key); }

    void check() {
        if (running || closing)
            return;
        checkedSize = sizeBytes;
        summary->setStyleSheet({});
        summary->setText(t("working"));
        boundary->setText(t("experiment"));
        detail->clear();
        retry->setEnabled(false);
        running = true;
        const auto started = flow.client.call("conditions", {{"lang", flow.t.code}, {"size", checkedSize}});
        if (started["event"] != "started")
            handle({});
    }

protected:
    void showEvent(QShowEvent *e) override {
        QDialog::showEvent(e);
        QTimer::singleShot(0, this, [this] { fitArea(this, true); });
    }

    void reject() override {
        // The read-only probe may wait for a slow disk. Dismiss immediately
        // and reuse that same in-flight query if the user reopens the report.
        if (running) {
            closing = true;
            hide();
            return;
        }
        QDialog::reject();
    }

public:
    Conditions(QWidget *owner, Flow &f, qint64 size)
        : QDialog(owner), flow(f), words(conditionText(f)), sizeBytes(size) {
        setObjectName("noUsb");
        setWindowTitle(t("title"));
        setAttribute(Qt::WA_DeleteOnClose, true);
        setStyleSheet(R"(
            QDialog#noUsb { background: #1E1218; }
            QTextBrowser { background: #2A1A22; border: 2px solid #0E080B; border-radius: 12px; padding: 8px; }
            QScrollBar:vertical { width: 10px; background: #1E1218; border-radius: 5px; }
            QScrollBar::handle:vertical { background: #835667; border-radius: 5px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        )");
        auto layout = new QVBoxLayout(this);
        auto heading = label(t("title"), "stage");
        boundary = label(t("experiment"), "dim");
        summary = label("");
        layout->addWidget(heading);
        layout->addWidget(boundary);
        layout->addWidget(summary);
        detail = new QTextBrowser;
        detail->setAccessibleName(t("title"));
        detail->document()->setDefaultStyleSheet("p { margin: 0 0 9px; }");
        layout->addWidget(detail, 1);
        auto row = new QHBoxLayout;
        retry = button(t("retry"));
        auto close = button(t("close"));
        row->addWidget(retry);
        row->addStretch();
        row->addWidget(close);
        layout->addLayout(row);
        connect(retry, &QPushButton::clicked, this, [this] { check(); });
        connect(close, &QPushButton::clicked, this, &Conditions::reject);
        resize(760, 640);
        check();
    }

    void reopen(qint64 bytes) {
        closing = false;
        updateSize(bytes);
        show();
        raise();
        activateWindow();
    }

    bool dismissed() const { return closing; }

    void updateSize(qint64 bytes) {
        if (sizeBytes == bytes)
            return;
        sizeBytes = bytes;
        check();
    }

    void handle(const QJsonObject &report) {
        if (!running)
            return;
        running = false;
        if (closing) {
            deleteLater();
            return;
        }
        if (checkedSize != sizeBytes) {
            check();
            return;
        }
        summary->setText(report["summary"].toString(t("unfinished")));
        summary->setStyleSheet("QLabel { color: " + report["color"].toString("#FFBE5A") +
                               "; font-weight: bold; }");
        boundary->setText(report["boundary"].toString(t("experiment")));
        detail->setHtml(report["body"].toString());
        detail->verticalScrollBar()->setValue(0);
        retry->setEnabled(true);
    }
};
} // namespace view
