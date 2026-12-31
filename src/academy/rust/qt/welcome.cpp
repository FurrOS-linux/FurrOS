#include "view.hpp"
#include "welcome_style.hpp"
#include <QDialog>
#include <QDialogButtonBox>
#include <QFontDatabase>
#include <QFormLayout>
#include <QFrame>
#include <QGraphicsDropShadowEffect>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QMouseEvent>
#include <QPlainTextEdit>
#include <QPointer>
#include <QProcess>
#include <QPushButton>
#include <QScrollArea>
#include <QScrollBar>
#include <QShortcut>
#include <QStackedWidget>
#include <QStandardPaths>
#include <QStyle>
#include <QVBoxLayout>
#include <QWindow>
#include <X11/Xlib.h>

static bool compositing() {
    if (!qgetenv("WAYLAND_DISPLAY").isEmpty())
        return true;
    auto *display = XOpenDisplay(nullptr);
    if (!display)
        return true;
    const auto name = "_NET_WM_CM_S" + QByteArray::number(DefaultScreen(display));
    auto owner = XGetSelectionOwner(display, XInternAtom(display, name.constData(), false));
    XCloseDisplay(display);
    return owner != 0;
}

class AccessDialog final : public QDialog {
    Callbacks send;
    const QJsonObject text;
    const QString helper;
    QProcess proc;
    QByteArray request;
    QPlainTextEdit *key = new QPlainTextEdit;
    QLineEdit *network = new QLineEdit;
    QDialogButtonBox *buttons = new QDialogButtonBox(QDialogButtonBox::Cancel);
    QPushButton *enable;
    QLabel *status;

    QString t(const char *id) const { return text.value(id).toString(); }
    QLabel *description(const char *id) {
        auto *label = new QLabel(id ? t(id) : QString());
        label->setWordWrap(true);
        label->setTextFormat(Qt::PlainText);
        return label;
    }
    void check() {
        enable->setEnabled(proc.state() == QProcess::NotRunning &&
                           !key->toPlainText().trimmed().isEmpty() &&
                           !network->text().trimmed().isEmpty());
    }
    void busy(bool active) {
        key->setEnabled(!active);
        network->setEnabled(!active);
        buttons->button(QDialogButtonBox::Cancel)->setEnabled(!active);
        if (active)
            enable->setEnabled(false);
        else
            check();
    }
    void apply() {
        auto line = key->toPlainText().trimmed();
        auto address = network->text().trimmed();
        if (line.toUcs4().size() > 16000) {
            status->setText(t("key"));
            return;
        }
        QMessageBox confirm(QMessageBox::Question, t("title"), t("confirm").replace("{0}", address),
                            QMessageBox::Yes | QMessageBox::Cancel, this);
        confirm.setTextFormat(Qt::PlainText);
        confirm.setDefaultButton(QMessageBox::Cancel);
        if (confirm.exec() != QMessageBox::Yes)
            return;
        request = QJsonDocument(QJsonObject{{"key", line}, {"network", address}})
                      .toJson(QJsonDocument::Compact);
        busy(true);
        status->setText(t("working"));
        proc.start("/usr/bin/pkexec", {"--disable-internal-agent", helper});
    }

  public:
    AccessDialog(Callbacks callbacks, const QJsonObject &words, QWidget *owner = nullptr)
        : QDialog(owner), send(callbacks), text(words.value("ssh").toObject()),
          helper(words.value("helper").toString()) {
        setWindowTitle(t("title"));
        resize(540, 330);
        key->setPlaceholderText("ssh-ed25519 …");
        key->setMaximumHeight(80);
        network->setPlaceholderText("192.168.1.20");
        network->setMaxLength(64);
        auto *form = new QFormLayout;
        form->addRow(t("key_label"), key);
        form->addRow("", description("key_hint"));
        form->addRow(t("network_label"), network);
        form->addRow("", description("network_hint"));
        status = description(nullptr);
        enable = buttons->addButton(t("enable"), QDialogButtonBox::ActionRole);
        auto *layout = new QVBoxLayout(this);
        layout->addWidget(description("intro"));
        layout->addLayout(form);
        layout->addWidget(status);
        layout->addStretch();
        layout->addWidget(buttons);
        check();
        connect(key, &QPlainTextEdit::textChanged, this, &AccessDialog::check);
        connect(network, &QLineEdit::textChanged, this, &AccessDialog::check);
        connect(enable, &QPushButton::clicked, this, &AccessDialog::apply);
        connect(buttons, &QDialogButtonBox::rejected, this, &AccessDialog::reject);
        connect(&proc, &QProcess::started, this, [this] {
            proc.write(request);
            proc.closeWriteChannel();
            request.clear();
        });
        connect(&proc, &QProcess::finished, this, [this](int code, QProcess::ExitStatus result) {
            auto message = QString::fromLatin1(proc.readAllStandardOutput()).trimmed();
            proc.readAllStandardError();
            busy(false);
            if (code == 0 && result == QProcess::NormalExit) {
                QMessageBox::information(this, t("title"), t("success"));
                accept();
            } else {
                status->setText(send("status", {{"code", code}, {"status", message}})
                                    .value("message")
                                    .toString());
            }
        });
        connect(&proc, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
            if (error == QProcess::FailedToStart) {
                request.clear();
                busy(false);
                status->setText(t("system"));
            }
        });
    }
    void reject() override {
        if (proc.state() == QProcess::NotRunning)
            QDialog::reject();
    }
};

class TourDialog final : public QDialog {
    Callbacks send;
    QJsonObject words;
    QString assets;
    const bool comp = compositing();
    QPointer<QScreen> monitor;
    QMetaObject::Connection geometry;
    QList<QPair<QLabel *, QPixmap>> pictures;
    QList<QFrame *> dots;
    QVBoxLayout *cardLayout;
    QStackedWidget *stack = new QStackedWidget;
    QPushButton *back;
    QPushButton *next;
    QLabel *help;
    QPoint drag;
    bool dragging = false;

    QString t(const char *id) const { return words.value(id).toString(); }
    static QPushButton *button(const QString &label, const char *name = "") {
        auto *b = new QPushButton(label);
        b->setCursor(Qt::PointingHandCursor);
        b->setObjectName(name);
        return b;
    }
    static QLabel *label(const QString &value, const char *name,
                         Qt::Alignment alignment = Qt::AlignCenter) {
        auto *l = new QLabel(value);
        l->setObjectName(name);
        l->setAlignment(alignment);
        l->setWordWrap(true);
        return l;
    }
    void addPage(int index, const QJsonArray &page) {
        const auto img = page[0].toString();
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 6, 0, 6);
        v->addStretch();
        if (!img.isEmpty()) {
            auto *pic = new QLabel;
            pic->setAlignment(Qt::AlignCenter);
            pictures.append(qMakePair(pic, QPixmap(assets + "/" + img)));
            v->addWidget(pic);
        }
        v->addWidget(label(page[1].toString(), "title"));
        auto *text =
            label(page[2].toString(), "text", img.isEmpty() ? Qt::AlignLeft : Qt::AlignCenter);
        text->setTextFormat(Qt::RichText);
        if (img.isEmpty())
            text->setStyleSheet("font-size: 17px; line-height: 160%;");
        v->addWidget(text);
        if (index == 1 && !t("center").isEmpty()) {
            auto *update = button(t("updateLabel"));
            connect(update, &QPushButton::clicked, this,
                    [this] { QProcess::startDetached(t("center"), {"--section", "updates"}); });
            v->addWidget(update, 0, Qt::AlignLeft);
        }
        if (index == 1 && !t("helper").isEmpty()) {
            auto *setup = button(words.value("ssh").toObject().value("title").toString());
            connect(setup, &QPushButton::clicked, this,
                    [this] { AccessDialog(send, words, this).exec(); });
            v->addWidget(setup, 0, Qt::AlignLeft);
        }
        v->addStretch();
        auto *scroll = new QScrollArea;
        scroll->setFrameShape(QFrame::NoFrame);
        scroll->setWidgetResizable(true);
        scroll->setStyleSheet(
            "QScrollArea, QScrollArea > QWidget > QWidget { background: transparent; }");
        scroll->setWidget(w);
        stack->addWidget(scroll);
    }

    void showPage(const char *event) {
        const auto result = send(event);
        if (result.value("done").toBool()) {
            accept();
            return;
        }
        int index = result.value("page").toInt();
        stack->setCurrentIndex(index);
        auto *scroll = qobject_cast<QScrollArea *>(stack->currentWidget());
        scroll->verticalScrollBar()->setValue(0);
        back->setVisible(result.value("back").toBool());
        help->setVisible(result.value("help").toBool());
        next->setText(result.value("next").toString());
        for (int i = 0; i < dots.size(); ++i) {
            auto *dot = dots[i];
            dot->setProperty("on", i == index ? "true" : "false");
            dot->style()->unpolish(dot);
            dot->style()->polish(dot);
        }
    }

    void adjust(QRect bounds) {
        bool compact = bounds.width() < 780 || bounds.height() < 560;
        int pad = comp && !compact ? 24 : 0;
        layout()->setContentsMargins(pad, pad, pad, pad);
        cardLayout->setContentsMargins(compact ? QMargins(12, 6, 12, 8) : QMargins(34, 18, 34, 24));
        int h = compact ? qBound(80, bounds.height() - 304, 230) : 230;
        int w = qBound(80, bounds.width() - 70, 520);
        for (const auto &pair : pictures)
            pair.first->setPixmap(
                pair.second.scaled(w, h, Qt::KeepAspectRatio, Qt::SmoothTransformation));
        resize(qMin(780, bounds.width()), qMin(560, bounds.height()));
        if (!bounds.contains(frameGeometry()))
            move(bounds.center() - rect().center());
    }
    void track(QScreen *display) {
        if (!display || monitor == display)
            return;
        disconnect(geometry);
        monitor = display;
        geometry = connect(display, &QScreen::availableGeometryChanged, this, &TourDialog::adjust);
        adjust(display->availableGeometry());
    }
    void showEvent(QShowEvent *e) override {
        QDialog::showEvent(e);
        if (!monitor) {
            connect(windowHandle(), &QWindow::screenChanged, this, &TourDialog::track,
                    Qt::UniqueConnection);
            track(screen());
        }
    }

    void mousePressEvent(QMouseEvent *e) override {
        if (e->button() == Qt::LeftButton) {
            drag = e->globalPosition().toPoint() - frameGeometry().topLeft();
            dragging = true;
        }
    }
    void mouseMoveEvent(QMouseEvent *e) override {
        if (dragging && (e->buttons() & Qt::LeftButton))
            move(e->globalPosition().toPoint() - drag);
    }
    void mouseReleaseEvent(QMouseEvent *) override { dragging = false; }

  public:
    TourDialog(Callbacks callbacks, const QJsonObject &config)
        : send(callbacks), words(config), assets(t("assets")) {
        const auto pages = words.value("pages").toArray();
        setWindowTitle(pages.at(0).toArray().at(1).toString());
        setWindowIcon(QIcon(assets + "/furros-logo.png"));
        setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
        if (comp) {
            setAttribute(Qt::WA_TranslucentBackground);
            setStyleSheet(TOUR_STYLE);
        } else
            setStyleSheet(QString(TOUR_STYLE) +
                          "QDialog { background: #1E1218; } #card { border-radius: 0; }");
        auto *outer = new QVBoxLayout(this);
        auto *card = new QFrame;
        card->setObjectName("card");
        if (comp) {
            auto *shadow = new QGraphicsDropShadowEffect;
            shadow->setBlurRadius(40);
            shadow->setOffset(0, 10);
            shadow->setColor(QColor(0, 0, 0, 170));
            card->setGraphicsEffect(shadow);
        }
        outer->addWidget(card);
        cardLayout = new QVBoxLayout(card);
        auto *top = new QHBoxLayout;
        auto *logo = new QLabel;
        logo->setPixmap(
            QPixmap(assets + "/furros-lockup.png").scaledToHeight(30, Qt::SmoothTransformation));
        top->addWidget(logo);
        top->addStretch();
        auto *skip = button(t("skip"), "skip");
        connect(skip, &QPushButton::clicked, this, &QDialog::reject);
        top->addWidget(skip);
        cardLayout->addLayout(top);
        for (int i = 0; i < pages.size(); ++i)
            addPage(i, pages.at(i).toArray());
        cardLayout->addWidget(stack, 1);
        help = label(t("help"), "help");
        help->setWordWrap(false);
        help->setOpenExternalLinks(true);
        cardLayout->addWidget(help);
        auto *bottom = new QHBoxLayout;
        back = button(t("back"));
        connect(back, &QPushButton::clicked, this, [this] { showPage("prev"); });
        bottom->addWidget(back);
        bottom->addStretch();
        for (int i = 0; i < pages.size(); ++i) {
            auto *dot = new QFrame;
            dot->setObjectName("dot");
            dot->setFixedSize(10, 10);
            dots.append(dot);
            bottom->addWidget(dot);
        }
        bottom->addStretch();
        next = button("", "primary");
        connect(next, &QPushButton::clicked, this, [this] { showPage("next"); });
        bottom->addWidget(next);
        cardLayout->addLayout(bottom);
        next->setDefault(true);
        next->setFocus();
        new QShortcut(Qt::Key_Left, this, [this] { showPage("prev"); });
        new QShortcut(Qt::Key_Right, this, [this] { showPage("next"); });
        showPage("page");
        adjust(screen()->availableGeometry());
    }
};

extern "C" int tour_welcome(Callbacks send) {
    int argc = 1;
    char name[] = "furros-welcome";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setApplicationName(name);
    app.setDesktopFileName(name);
    send.listen(app);
    if (QFontDatabase::families().contains("Nunito"))
        app.setFont(QFont("Nunito", 11));
    const auto config = send("boot");
    TourDialog dialog(send, config);
    const auto shot = config.value("screenshot").toString();
    dialog.show();
    if (!shot.isEmpty())
        QTimer::singleShot(500, &dialog, [&] { app.exit(dialog.grab().save(shot) ? 0 : 1); });
    int result = app.exec();
    if (!result && shot.isEmpty() && dialog.result() == QDialog::Accepted &&
        !config.value("noSchool").toBool() &&
        !QStandardPaths::findExecutable("furros-academy").isEmpty())
        QProcess::startDetached("furros-academy", {"--welcome"});
    return result;
}

extern "C" int tour_ssh_setup(Callbacks send) {
    int argc = 1;
    char name[] = "furros-ssh-setup";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setDesktopFileName(name);
    send.listen(app);
    const auto config = send("boot");
    if (config.value("helper").toString().isEmpty()) {
        auto words = config.value("ssh").toObject();
        QMessageBox::warning(nullptr, words.value("title").toString(),
                             words.value("local").toString());
        return 1;
    }
    AccessDialog(send, config).exec();
    return 0;
}
