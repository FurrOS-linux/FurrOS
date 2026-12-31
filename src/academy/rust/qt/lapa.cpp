#include "view.hpp"
#include "lapa_style.hpp"
#include <QFileInfo>
#include <QMenu>
#include <QProcess>
#include <QSocketNotifier>
#include <QStandardPaths>
#include <QSystemTrayIcon>
#include <sys/stat.h>

namespace {
constexpr auto center = "/usr/local/bin/furros-control-center";
constexpr auto icons = "/usr/share/furros/lapa/";

void launch(QString program, QStringList args = {}) {
    const auto direct = [program, args] { QProcess::startDetached(program, args); };
    const auto systemd = QStandardPaths::findExecutable("systemd-run");
    const auto runtime = qgetenv("XDG_RUNTIME_DIR");
    struct stat status{};
    if (systemd.isEmpty() || runtime.isEmpty() ||
        ::stat((runtime + "/systemd/private").constData(), &status) != 0 ||
        !S_ISSOCK(status.st_mode)) {
        direct();
        return;
    }
    auto *run = new QProcess(qApp);
    run->setStandardOutputFile(QProcess::nullDevice());
    run->setStandardErrorFile(QProcess::nullDevice());
    QObject::connect(run, &QProcess::errorOccurred, run, [run, direct](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            direct();
            run->deleteLater();
        }
    });
    QObject::connect(run, &QProcess::finished, run,
                     [run, direct](int code, QProcess::ExitStatus exit) {
                         if (code != 0 || exit != QProcess::NormalExit)
                             direct();
                         run->deleteLater();
                     });
    run->start(systemd, QStringList{"--user", "--quiet", "--collect", "--", program} + args);
}

void section(const QString &name) {
    launch(center, {"--section", name});
}
} // namespace

extern "C" int lapa_tray(Callbacks send) {
    int argc = 1;
    char name[] = "furros-lapa";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setApplicationName(name);
    app.setDesktopFileName(name);
    app.setQuitOnLastWindowClosed(false);
    send.listen(app);
    const auto config = send("boot");
    const auto labels = config.value("labels").toObject();
    const auto label = [&](const char *key) { return labels.value(key).toString(); };
    QMenu menu;
    menu.setStyleSheet(QString::fromUtf8(MENU_STYLE));
    const auto page = [&](const char *key, QString page) {
        menu.addAction(label(key), [page] { section(page); });
    };
    page("about", "system");
    page("ach", "achievements");
    const auto school = QStandardPaths::findExecutable("furros-academy");
    if (!school.isEmpty())
        menu.addAction(label("school"), [school] { launch(school); });
    page("walls", "appearance");
    page("pack", "pack");
    page("update", "updates");
    menu.addSeparator();
    menu.addAction(label("hide"), [&] {
        send("hide");
        app.quit();
    });
    QSystemTrayIcon tray(QIcon(QString(icons) + "lapa-wave-small.png"));
    tray.setToolTip(label("tip"));
    tray.setContextMenu(&menu);
    QObject::connect(&tray, &QSystemTrayIcon::activated, &app,
                     [](QSystemTrayIcon::ActivationReason why) {
                         if (why == QSystemTrayIcon::Trigger)
                             section("system");
                     });
    QObject::connect(&tray, &QSystemTrayIcon::messageClicked, &app, [] { section("achievements"); });
    QTimer retry;
    const auto ensure = [&] {
        if (!QSystemTrayIcon::isSystemTrayAvailable()) {
            if (!retry.isActive())
                retry.start(3000);
            return;
        }
        retry.stop();
        tray.show();
    };
    QObject::connect(&retry, &QTimer::timeout, &app, ensure);
    ensure();
    const int fd = config.value("fd").toInt(-1);
    if (fd >= 0) {
        auto *notifier = new QSocketNotifier(fd, QSocketNotifier::Read, &app);
        QObject::connect(notifier, &QSocketNotifier::activated, &app, [&] {
            bool ready = tray.isVisible() && QSystemTrayIcon::isSystemTrayAvailable();
            if (send("command", {{"ready", ready}}).value("close").toBool())
                app.quit();
        });
    }
    QTimer pump, checks;
    QObject::connect(&pump, &QTimer::timeout, &app, [&] {
        const auto batch = send("messages");
        if (batch.value("active").toBool())
            return;
        pump.stop();
        const auto messages = batch.value("messages").toArray();
        const auto icon = QString(icons) + "lapa-heart-small.png";
        for (const auto &row : messages) {
            const auto pair = row.toArray();
            if (pair.size() != 2)
                continue;
            const auto title = pair[0].toString();
            const auto body = pair[1].toString();
            if (tray.isVisible() && QSystemTrayIcon::isSystemTrayAvailable() &&
                QSystemTrayIcon::supportsMessages()) {
                tray.showMessage(title, body, QIcon(icon), 8000);
            } else if (!QStandardPaths::findExecutable("notify-send").isEmpty()) {
                QProcess::startDetached("notify-send", {"-a", "FurrOS", "-i", icon, title, body});
            }
        }
    });
    const auto check = [&] {
        send("check");
        pump.start(200);
    };
    QObject::connect(&checks, &QTimer::timeout, &app, check);
    checks.start(5 * 60 * 1000);
    QTimer::singleShot(20000, &app, check);
    return app.exec();
}
