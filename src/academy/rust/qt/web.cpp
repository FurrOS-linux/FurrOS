#include "view.hpp"
#include <QClipboard>
#include <QDesktopServices>
#include <QDir>
#include <QMainWindow>
#include <QWebChannel>
#include <QWebEnginePage>
#include <QWebEngineProfile>
#include <QWebEngineScript>
#include <QWebEngineScriptCollection>
#include <QWebEngineSettings>
#include <QWebEngineView>

class WebBridge final : public QObject {
    Q_OBJECT
    Callbacks send;

  public:
    explicit WebBridge(Callbacks callbacks) : send(callbacks) {}
  public slots:
    void runInTerminal(const QString &command) { send("web-terminal", {{"command", command}}); }
    void saveProgress(const QString &text) { send("web-save", {{"json", text}}); }
    void copy(const QString &text) { QApplication::clipboard()->setText(text); }
};

class LessonPage final : public QWebEnginePage {
    const QString document;

  public:
    LessonPage(QWebEngineProfile *profile, const QString &path, QObject *parent)
        : QWebEnginePage(profile, parent), document(QFileInfo(path).canonicalFilePath()) {}
    bool acceptNavigationRequest(const QUrl &url, NavigationType kind, bool main) override {
        if (!main)
            return false;
        if (kind == NavigationTypeLinkClicked &&
            (url.scheme() == "http" || url.scheme() == "https" || url.scheme() == "mailto"))
            QDesktopServices::openUrl(url);
        return !document.isEmpty() && url.isLocalFile() &&
               QFileInfo(url.toLocalFile()).canonicalFilePath() == document;
    }
    QWebEnginePage *createWindow(WebWindowType) override { return nullptr; }
};

extern "C" int school_web(Callbacks send) {
    int argc = 1;
    char name[] = "furros-academy";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setApplicationName(name);
    app.setDesktopFileName(name);
    send.listen(app);
    const auto config = send("boot");
    const auto storage = config.value("storage").toString();
    if (!QDir().mkpath(storage))
        return 2;
    const auto target = config.value("screenshot").toString();
    const auto index = config.value("web").toString() + "/index.html";
    QWebEngineProfile profile("furros-academy");
    profile.setPersistentStoragePath(storage);
    auto *settings = profile.settings();
    settings->setAttribute(QWebEngineSettings::LocalContentCanAccessFileUrls, true);
    settings->setAttribute(QWebEngineSettings::LocalContentCanAccessRemoteUrls, false);
    settings->setAttribute(QWebEngineSettings::JavascriptCanAccessClipboard, false);

    WebBridge bridge(send);
    QMainWindow window;
    window.setWindowTitle(config.value("title").toString() + " · FurrOS");
    window.setWindowIcon(QIcon(config.value("assets").toString() + "/furros-logo.png"));
    fit(window, 1280, 860);
    auto *view = new QWebEngineView;
    auto *page = new LessonPage(&profile, index, view);
    view->setPage(page);
    const auto saved = config.value("saved").toObject();
    if (!saved.isEmpty()) {
        QWebEngineScript restore;
        restore.setInjectionPoint(QWebEngineScript::DocumentCreation);
        restore.setWorldId(QWebEngineScript::MainWorld);
        auto state = QString::fromUtf8(QJsonDocument(saved).toJson(QJsonDocument::Compact));
        auto literal = QJsonDocument(QJsonArray{state}).toJson(QJsonDocument::Compact);
        restore.setSourceCode("window.furrosSavedProgress = JSON.parse(" +
                              QString::fromUtf8(literal) + "[0])");
        page->scripts().insert(restore);
    }
    auto *channel = new QWebChannel(page);
    channel->registerObject("furros", &bridge);
    page->setWebChannel(channel);
    const auto setTitle = [&window](const QString &title) {
        if (!title.isEmpty())
            window.setWindowTitle(title + " · FurrOS");
    };
    window.setCentralWidget(view);
    window.show();
    // A stalled GPU process may never send loadFinished or a crash signal.
    // Only the first local load is timed. The launcher handles exit 2 by
    // opening the native reader with the original arguments and progress.
    QTimer startup;
    startup.setSingleShot(true);
    QObject::connect(&startup, &QTimer::timeout, &window, [] { QCoreApplication::exit(2); });
    startup.start(15000);
    bool loaded = false;
    QObject::connect(page, &QWebEnginePage::loadFinished, &window, [=, &loaded, &startup](bool ok) {
        startup.stop();
        // Ignore the document's placeholder title until the selected language is ready.
        if (ok && !loaded) {
            setTitle(page->title());
            QObject::connect(page, &QWebEnginePage::titleChanged, view, setTitle);
        }
        if (ok && !target.isEmpty()) {
            QTimer::singleShot(1800, view,
                               [=] { QCoreApplication::exit(view->grab().save(target) ? 0 : 1); });
        } else if (!ok && !loaded) {
            QCoreApplication::exit(target.isEmpty() ? 2 : 1);
        }
        loaded |= ok;
    });
    QObject::connect(page, &QWebEnginePage::renderProcessTerminated, &window,
                     [](QWebEnginePage::RenderProcessTerminationStatus status, int) {
                         if (status != QWebEnginePage::NormalTerminationStatus)
                             QCoreApplication::exit(2);
                     });
    view->setUrl(QUrl(config.value("url").toString()));
    return app.exec();
}
#include "web.moc"
