// Qt Widgets presentation for the small update dialog. Rust supplies state,
// translated text and the approved program and argument lists.
#include <QApplication>
#include <QCloseEvent>
#include <QComboBox>
#include <QDesktopServices>
#include <QDialog>
#include <QDialogButtonBox>
#include <QIcon>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QProcess>
#include <QPushButton>
#include <QScreen>
#include <QThread>
#include <QUrl>
#include <QVBoxLayout>

extern "C" char *furros_dialog_query(const char *action, const char *value);
extern "C" void furros_dialog_free(char *response);

namespace {
QJsonValue query(const char *action, const QString &value = {}) {
    char *result = furros_dialog_query(action, value.toUtf8().constData());
    if (!result) return {};
    auto reply = QJsonDocument::fromJson(QByteArray(result)).object();
    furros_dialog_free(result);
    return reply.value("value");
}

QStringList command(const QJsonValue &value) {
    QStringList args;
    for (const auto &s : value.toArray()) args.append(s.toString());
    return args;
}

bool launch(QStringList args) {
    if (args.isEmpty()) return false;
    QString program = args.takeFirst();
    return QProcess::startDetached(program, args);
}

void fit(QWidget &widget, QSize wanted) {
    auto screen = widget.screen();
    if (screen) wanted = wanted.boundedTo(screen->availableGeometry().size() - QSize(16, 40));
    widget.resize(wanted);
}

class BootDialog : public QDialog {
public:
    using QDialog::QDialog;
    QProcess process;
    void reject() override {
        if (process.state() == QProcess::NotRunning) QDialog::reject();
    }
};

class Probe : public QThread {
public:
    QJsonObject result;
    bool check = false;
    void run() override { result = query(check ? "check" : "probe").toObject(); }
};

class Window : public QWidget {
    const QJsonObject settings = query("init").toObject();
    const QJsonObject labels = settings["labels"].toObject();
    QLabel *status, *link;
    QPlainTextEdit *details;
    QPushButton *check, *install, *boot, *drivers;
    QStringList driverCommand;
    Probe worker;
    QString word(const QString &key) const { return labels.value(key).toString(); }

    void probe(bool doCheck) {
        if (worker.isRunning()) return;
        check->setEnabled(false);
        install->setEnabled(false);
        status->setText(word(doCheck ? "checking" : "working"));
        details->hide();
        worker.check = doCheck;
        worker.start();
    }

    void complete() {
        worker.wait();
        const auto &info = worker.result;
        status->setText(info["text"].toString(word("unknown")));
        status->setFocus();
        details->setPlainText(info["details"].toString());
        details->setVisible(!details->toPlainText().isEmpty());
        link->setVisible(info["link"].toBool());
        check->setEnabled(info["available"].toBool());
        install->setEnabled(info["available"].toBool());
        driverCommand = command(info["drivers"]);
        drivers->setVisible(!driverCommand.isEmpty());
        boot->setVisible(info["boot"].toBool());
    }

    bool confirm(QWidget *parent, const QString &title, const QString &body) {
        return QMessageBox::question(parent, title, body, QMessageBox::Yes | QMessageBox::No,
                                     QMessageBox::No) == QMessageBox::Yes;
    }

    void bootSettings() {
        auto groups = query("boot").toArray();
        if (groups.isEmpty()) {
            QMessageBox::warning(this, word("boot_settings"), word("boot_unavailable"));
            return;
        }
        BootDialog dialog(this);
        dialog.setWindowTitle(word("boot_settings"));
        auto *layout = new QVBoxLayout(&dialog);
        auto *rows = new QWidget(&dialog);
        auto *fields = new QVBoxLayout(rows);
        layout->addWidget(rows);
        auto *message = new QLabel;
        message->setTextFormat(Qt::PlainText);
        message->setWordWrap(true);
        layout->addWidget(message);
        auto *actions = new QDialogButtonBox(QDialogButtonBox::Close);
        layout->addWidget(actions);
        connect(actions, &QDialogButtonBox::rejected, &dialog, &BootDialog::reject);
        auto &process = dialog.process;
        process.setProcessChannelMode(QProcess::MergedChannels);
        auto finish = [&](bool success) {
            QString output = QString::fromUtf8(process.readAllStandardOutput()).trimmed();
            QString result = word(success ? "boot_saved" : "boot_failed");
            if (!success && !output.isEmpty()) result += "\n" + output.left(2000);
            message->setText(result);
            rows->setEnabled(true);
            actions->setEnabled(true);
        };
        connect(&process, &QProcess::finished, &dialog, [&](int rc, QProcess::ExitStatus exit) {
            finish(!rc && exit == QProcess::NormalExit);
        });
        connect(&process, &QProcess::errorOccurred, &dialog, [&](QProcess::ProcessError e) {
            if (e == QProcess::FailedToStart) finish(false);
        });
        for (auto item : groups) {
            auto group = item.toObject();
            auto field = group.value("field").toString();
            auto *title = new QLabel(word("boot_" + field));
            fields->addWidget(title);
            auto *row = new QHBoxLayout;
            fields->addLayout(row);
            auto *combo = new QComboBox;
            title->setBuddy(combo);
            combo->addItem(word("boot_choose"));
            for (auto option : group["choices"].toArray()) {
                auto pair = option.toArray();
                combo->addItem(pair.at(1).toString(), pair.at(0).toString());
            }
            combo->setCurrentIndex(qMax(0, combo->findData(group.value("value").toString())));
            row->addWidget(combo, 1);
            auto *save = new QPushButton(word("boot_save"));
            row->addWidget(save);
            save->setEnabled(false);
            connect(combo, &QComboBox::currentIndexChanged, save, [save](int i) { save->setEnabled(i > 0); });
            connect(save, &QPushButton::clicked, &dialog, [&, field, combo]() {
                if (combo->currentIndex() < 1 || process.state() != QProcess::NotRunning) return;
                if (!confirm(&dialog, word("boot_settings"),
                             word("boot_confirm").replace("{}", combo->currentText()))) return;
                auto args = command(query(field.toUtf8().constData(), combo->currentData().toString()));
                if (args.isEmpty()) {
                    message->setText(word("boot_unavailable"));
                    return;
                }
                rows->setEnabled(false);
                actions->setEnabled(false);
                message->clear();
                auto program = args.takeFirst();
                process.start(program, args);
            });
        }
        dialog.exec();
    }

    void showText(bool driver) {
        QDialog dialog(this);
        dialog.setWindowTitle(driver ? word("drivers") : word("guide").remove('&'));
        fit(dialog, QSize(640, 430));
        auto *layout = new QVBoxLayout(&dialog);
        auto *output = new QPlainTextEdit(driver ? word("working") : word("recovery"));
        output->setAccessibleName(dialog.windowTitle());
        output->setReadOnly(true);
        layout->addWidget(output);
        auto *actions = new QDialogButtonBox(QDialogButtonBox::Close);
        connect(actions, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
        layout->addWidget(actions);
        QProcess process;
        if (driver) {
            if (driverCommand.isEmpty()) return;
            process.setProcessChannelMode(QProcess::MergedChannels);
            connect(&process, &QProcess::finished, &dialog, [&, output](int rc, QProcess::ExitStatus exit) {
                auto text = QString::fromUtf8(process.readAllStandardOutput()).trimmed();
                if (text.isEmpty()) text = word(rc || exit != QProcess::NormalExit ? "open_failed" : "no_drivers");
                output->setPlainText(text);
            });
            connect(&process, &QProcess::errorOccurred, &dialog, [this, output]() {
                output->setPlainText(word("open_failed"));
            });
            process.start(driverCommand.first(), driverCommand.mid(1));
        } else {
            auto snap = query("snapshots").toObject();
            if (!snap.isEmpty()) {
                auto *open = actions->addButton(snap["title"].toString(), QDialogButtonBox::ActionRole);
                connect(open, &QPushButton::clicked, &dialog, [&, snap]() {
                    if (!launch(command(snap["command"])))
                        QMessageBox::warning(&dialog, dialog.windowTitle(), word("snapshot_error"));
                });
            }
        }
        dialog.exec();
        if (process.state() != QProcess::NotRunning) {
            process.kill();
            process.waitForFinished(1000);
        }
    }

public:
    Window() {
        setWindowTitle(word("title"));
        QApplication::setApplicationName(windowTitle());
        fit(*this, QSize(590, 330));
        auto *layout = new QVBoxLayout(this);
        status = new QLabel;
        status->setTextFormat(Qt::PlainText);
        status->setWordWrap(true);
        status->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
        layout->addWidget(status);
        details = new QPlainTextEdit;
        details->setAccessibleName(word("check_output"));
        details->setReadOnly(true);
        details->hide();
        layout->addWidget(details);
        link = new QLabel("<a href=\"" + settings["migration"].toString() + "\">" + word("migration_link") + "</a>");
        link->setOpenExternalLinks(true);
        link->setTextInteractionFlags(Qt::LinksAccessibleByMouse | Qt::LinksAccessibleByKeyboard);
        link->hide();
        layout->addWidget(link);
        layout->addStretch();
        check = new QPushButton(word("check"));
        install = new QPushButton(word("install"));
        auto *guide = new QPushButton(word("guide"));
        layout->addWidget(check);
        layout->addWidget(install);
        layout->addWidget(guide);
        auto *tools = new QHBoxLayout;
        layout->addLayout(tools);
        for (auto v : settings["tools"].toArray()) {
            auto item = v.toObject();
            auto *open = new QPushButton(item.value("label").toString());
            tools->addWidget(open);
            connect(open, &QPushButton::clicked, this, [this, item]() {
                if (!launch({item.value("path").toString()}))
                    QMessageBox::warning(this, windowTitle(), word("open_failed"));
            });
        }
        auto *mirrors = new QPushButton(word("mirrors"));
        tools->addWidget(mirrors);
        connect(mirrors, &QPushButton::clicked, this, [this]() {
            QDesktopServices::openUrl(QUrl(settings.value("mirrors").toString()));
        });
        boot = new QPushButton(word("boot_settings"));
        boot->hide();
        layout->addWidget(boot);
        drivers = new QPushButton(word("drivers"));
        drivers->hide();
        layout->addWidget(drivers);
        connect(&worker, &QThread::finished, this, &Window::complete);
        connect(boot, &QPushButton::clicked, this, &Window::bootSettings);
        connect(drivers, &QPushButton::clicked, this, [this]() { showText(true); });
        connect(guide, &QPushButton::clicked, this, [this]() { showText(false); });
        connect(check, &QPushButton::clicked, this, [this]() { probe(true); });
        connect(install, &QPushButton::clicked, this, [this]() {
            if (!confirm(this, windowTitle(), word("confirm"))) return;
            bool opened = launch(command(query("install")));
            status->setText(word(opened ? "terminal" : "terminal_error"));
            status->setFocus();
        });
        probe(false);
    }
    ~Window() override { worker.wait(); }
};
} // namespace

extern "C" int furros_update_view(int argc, char **argv) {
    QApplication app(argc, argv);
    app.setWindowIcon(QIcon::fromTheme("system-software-update"));
    Window window;
    window.show();
    return app.exec();
}
