#include "welcome.hpp"
#include "setup.hpp"
#include "live.hpp"
#include "download.hpp"
#include "usb.hpp"
#ifdef Q_OS_WIN
#include <QtCore/qt_windows.h>
#endif

static void initResources() {
    Q_INIT_RESOURCE(downloader);
}

namespace view {
class Window final : public QWidget {
#ifdef FURROS_UI_TEST
    friend class Scenario;
#endif
    Language t;
    QJsonObject options;
    Backdrop *back;
    QStackedLayout *stack;
    QMap<QString, Frame *> frames;
    QMap<QString, Page *> pages;
    QPointer<QScreen> current;
    bool center = true;
    QString currentPage;

    Client client;
    Flow flow;
    QTimer poll;
    Setup *setup = nullptr;
    Download *download = nullptr;
    Usb *usb = nullptr;
    Done *done = nullptr;
    Live *live = nullptr;
    ErrorPage *error = nullptr;
    bool closing = false;
    bool closeReady = false;

    void handle(const QJsonObject &event) {
        const auto name = event["event"].toString();
        const auto task = event["task"].toString();
        if (name == "closed") {
            poll.stop();
            // The first close event can still be on the stack. Accept the next
            // one only after the controller has joined all cancellable work.
            closeReady = true;
            QTimer::singleShot(0, this, [this] { close(); });
            return;
        }
        if (closing || name.isEmpty())
            return;
        if (name == "updates" || name == "upgraded" ||
            (name == "error" && (task == "check_update" || task == "upgrade"))) {
            if (setup)
                setup->updates(event);
            return;
        }
        if (name == "repair") {
            repairResult(this, flow, event["code"].toInt(1));
            return;
        }
        if (name == "live_offer" || name == "live_unavailable") {
            if (!flow.written && flow.verified()) {
                flow.liveState = name == "live_offer" ? "offered" : "unavailable";
                if (currentPage == "done")
                    done->offer();
            }
            return;
        }
        if (name == "live" || name == "live_progress" || (name == "error" && task == "live")) {
            if (live)
                live->handle(event);
            return;
        }
        if (name == "conditions") {
            if (setup)
                setup->report(event);
            return;
        }
        if (name == "guide" || name == "power" || (name == "error" && (task == "guide" || task == "power"))) {
            if (done)
                done->handle(event);
            return;
        }
        if (name == "found")
            setup->found(event["builds"].toArray());
        else if (name == "saved")
            setup->checked(event);
        else if (name == "started" && (task == "download" || task == "write")) {
            download->writeMode(task == "write");
            display("download");
        } else if (name == "progress")
            download->progress(event);
        else if (name == "paused") {
            setup->clearResume();
            display("setup");
        } else if (name == "done") {
            setup->clearResume();
            flow.liveState.clear();
            flow.written = false;
            flow.image = event;
            display("done");
        } else if (name == "written") {
            flow.liveState.clear();
            flow.written = true;
            display("done");
        } else if (name == "disks")
            usb->scanned(event);
        else if (name == "error") {
            if (task == "release")
                setup->failed(event["message"].toString(t("error")));
            else if (task == "disks")
                usb->scanned(event);
            else if (task == "write") {
                usb->error(event);
                display("usb");
            } else {
                error->error(event);
                display("error");
            }
        }
    }

    void drain() {
        for (int i = 0; i < 32; ++i) {
            auto e = client.call("poll");
            if (e.isEmpty())
                break;
            handle(e);
            if (e["event"] == "closed")
                break;
        }
    }

    void add(const QString &name, Page *page) {
        page->setProperty("view", name);
        pages[name] = page;
        auto frame = new Frame(page);
        frames[name] = frame;
        stack->addWidget(frame);
    }

    void fit() {
        fitArea(this, center);
        center = false;
        if (!currentPage.isEmpty())
            frames[currentPage]->fit();
    }

    void monitor() {
        if (current != screen()) {
            if (current)
                disconnect(current, nullptr, this, nullptr);
            current = screen();
            if (current)
                connect(current, &QScreen::availableGeometryChanged, this,
                        [this] { QTimer::singleShot(0, this, [this] { fit(); }); });
        }
        fit();
        QTimer::singleShot(100, this, [this] { fit(); });
    }

    void display(const QString &name) {
        if (!pages.contains(name))
            return;
        if (!currentPage.isEmpty())
            pages[currentPage]->leave();
        currentPage = name;
        auto frame = frames[name];
        stack->setCurrentWidget(frame);
        frame->fit();
        frame->reset();
        auto page = pages[name];
        fadeIn(page);
        page->setFocus();
        page->enter();
        frame->fit();
    }

    void choose(const QString &code) {
        t.code = code;
        setup = new Setup(flow);
        download = new Download(flow);
        add("setup", setup);
        add("download", download);
        usb = new Usb(flow);
        done = new Done(flow, [this] { setup->showConditions(true); });
        error = new ErrorPage(flow);
        live = new Live(flow, [this] { setup->showConditions(true); }, [this] { frames["live"]->reset(); });
        add("live", live);
        add("usb", usb);
        add("done", done);
        add("error", error);
        add("intro", new Intro(t, [this] { display("setup"); }));
        display(options["no_intro"].toBool() ? "setup" : "intro");
    }

public:
    Window(QJsonObject opts, Client api)
        : options(std::move(opts)), client(api), flow{t,
                                                      options,
                                                      client,
                                                      [this](auto name) { display(name); },
                                                      [this](auto e) { handle(e); },
                                                      [this] { fit(); },
                                                      {},
                                                      {},
                                                      false,
                                                      {}} {
        connect(&poll, &QTimer::timeout, this, &Window::drain);
        poll.start(80);
        setWindowTitle("FurrOS Downloader");
        resize(1000, 660);
        back = new Backdrop(this);
        auto root = new QVBoxLayout(this);
        root->setContentsMargins(0, 0, 0, 0);
        auto holder = new QWidget(this);
        stack = new QStackedLayout(holder);
        root->addWidget(holder);
        add("lang", new Languages(t, [this](auto code) { choose(code); }));
        back->lower();
        QTimer::singleShot(150, this, [this] {
            if (!options["qa"].isString() && options["lang"].isString())
                choose(options["lang"].toString());
            else
                display("lang");
        });
        if (options["snapshot"].isString()) {
            QTimer::singleShot(1200, this,
                               [this] { qApp->exit(grab().save(options["snapshot"].toString()) ? 0 : 6); });
        }
    }

protected:
#ifdef Q_OS_WIN
    bool nativeEvent(const QByteArray &type, void *message, qintptr *result) override {
        // Use the ALT context captured when the key was pressed. The modifier
        // may already be released by the time the event loop handles the key.
        if (type == "windows_generic_MSG" && message && isEnabled() &&
            !QApplication::activeModalWidget() && !QApplication::activePopupWidget()) {
            const auto &msg = *static_cast<const MSG *>(message);
            if (msg.message == WM_SYSKEYDOWN && msg.wParam == VK_F4 && (msg.lParam & (1L << 29))) {
                if (!(msg.lParam & (1L << 30)))
                    close(); // the same worker / active USB write checks as the title bar
                if (result)
                    *result = 0;
                return true;
            }
        }
        return QWidget::nativeEvent(type, message, result);
    }
#endif

    void closeEvent(QCloseEvent *e) override {
        if (closeReady) {
            e->accept();
            return;
        }
        e->ignore();
        if (closing || flow.repairBusy || flow.updateBusy)
            return;
        auto event = client.call("close");
        if (event["event"] == "busy") {
            if (currentPage == "download" && download)
                download->explainWrite();
            return;
        }
        closing = true;
        if (setup)
            setup->leave();
        setWindowTitle(t("closing"));
        setEnabled(false);
        handle(event);
    }

    void resizeEvent(QResizeEvent *) override { back->setGeometry(rect()); }

    void showEvent(QShowEvent *) override {
        QTimer::singleShot(0, this, [this] { monitor(); });
    }

    bool event(QEvent *e) override {
        if ((e->type() == QEvent::ScreenChangeInternal
#if QT_VERSION >= QT_VERSION_CHECK(6, 6, 0)
             || e->type() == QEvent::DevicePixelRatioChange
#endif
             ) &&
            isVisible())
            QTimer::singleShot(0, this, [this] { monitor(); });
        return QWidget::event(e);
    }
};
} // namespace view

#ifdef FURROS_UI_TEST
#include "qa.hpp"
#endif
extern "C" int downloader_ui(const char *options, void *context, char *(*send)(void *, const char *),
                             void (*release)(char *)) {
    initResources();
    char program[] = "furros-downloader";
    char *args[] = {program, nullptr};
    int argc = 1;
    QApplication::setAttribute(Qt::AA_DontUseNativeDialogs);
    QApplication app(argc, args);
    view::theme(app);
    view::Window window(QJsonDocument::fromJson(options).object(), view::Client(context, send, release));
    window.show();
#ifdef FURROS_UI_TEST
    if (QJsonDocument::fromJson(options).object()["qa"].isString()) {
        QTimer::singleShot(300, &window, [&window] { qApp->exit(view::Scenario(window).run()); });
    }
#endif
    return app.exec();
}
