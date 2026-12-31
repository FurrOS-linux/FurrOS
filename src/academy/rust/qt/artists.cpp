#include "view.hpp"
#include <QComboBox>
#include <QDesktopServices>
#include <QFileInfo>
#include <QMainWindow>
#include <QTextBrowser>
#include <QShortcut>
#include <QScrollBar>
#include <QVBoxLayout>
#include <QWebEnginePage>
#include <QWebEngineView>

namespace {
void externalLink(const QUrl &url) {
    if (url.scheme() == "https" || url.scheme() == "mailto")
        QDesktopServices::openUrl(url);
}

class CreditsPage final : public QWebEnginePage {
    const QString document;
  public:
    CreditsPage(QObject *parent, const QString &path)
        : QWebEnginePage(parent), document(QFileInfo(path).canonicalFilePath()) {}
    bool acceptNavigationRequest(const QUrl &url, NavigationType kind, bool main) override {
        if (!main) return false;
        if (kind == NavigationTypeLinkClicked) externalLink(url);
        return !document.isEmpty() && url.isLocalFile() &&
               QFileInfo(url.toLocalFile()).canonicalFilePath() == document;
    }
    QWebEnginePage *createWindow(WebWindowType) override { return nullptr; }
};

void simpleReader(QMainWindow &window, Callbacks send, QUrl url) {
    if (window.findChild<QTextBrowser *>()) return;
    auto *panel = new QWidget;
    panel->setStyleSheet("QWidget {background:#180f16;color:#fff4ec;} "
                         "QComboBox {padding:3px 8px; border:1px solid #835468; border-radius:5px; background:#2a1a22;}"
                         "QComboBox:focus {border:1px solid #ff95b9;}");
    auto *layout = new QVBoxLayout(panel);
    auto *language = new QComboBox;
    language->setAccessibleName("Язык / Language");
    language->addItem("Русский", "ru");
    language->addItem("English", "en");
    language->addItem("Polski", "pl");
    language->addItem("Español", "es");
    language->addItem("Deutsch", "de");
    language->setCurrentIndex(language->findData(url.fragment()));
    auto *text = new QTextBrowser;
    text->setOpenLinks(false);
    new QShortcut(QKeySequence(Qt::Key_F6), panel, [=] {
        if (language->hasFocus()) text->setFocus();
        else language->setFocus();
    });
    new QShortcut(QKeySequence::MoveToEndOfDocument, panel, [=] {
        text->verticalScrollBar()->triggerAction(QAbstractSlider::SliderToMaximum);
    });
    new QShortcut(QKeySequence::MoveToStartOfDocument, panel, [=] {
        text->verticalScrollBar()->triggerAction(QAbstractSlider::SliderToMinimum);
    });
    text->document()->setBaseUrl(url.adjusted(QUrl::RemoveFilename | QUrl::RemoveFragment));
    text->document()->setDefaultStyleSheet(
        "body {color:#fff4ec;} a,h1,h2 {color:#ff95b9;} h3, strong {color:#89e9de;}");
    text->setStyleSheet("QTextBrowser {background:#180f16;color:#fff4ec;padding:10px;}");
    QObject::connect(text, &QTextBrowser::anchorClicked, text, externalLink);
    auto update = [=, &window] {
        const auto page = send("read", {{"lang", language->currentData().toString()}});
        window.setWindowTitle(page.value("title").toString());
        text->setHtml(page.value("body").toString());
    };
    QObject::connect(language, &QComboBox::currentIndexChanged, text, update);
    layout->addWidget(language, 0, Qt::AlignRight);
    layout->addWidget(text, 1);
    window.setCentralWidget(panel);
    update();
    text->setFocus();
}
}

extern "C" int show_credits(Callbacks send) {
    int argc = 1;
    char name[] = "furros-artists";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setDesktopFileName(name);
    send.listen(app);
    QMainWindow window;
    auto config = send("open");
    auto file = config.value("file").toString();
    auto url = QUrl::fromLocalFile(file);
    url.setFragment(config.value("lang").toString());
    window.setWindowIcon(QIcon(QFileInfo(file).absolutePath() + "/furros-logo.png"));
    auto fallback = [=, &window] { simpleReader(window, send, url); };
    if (config.value("simple").toBool()) {
        fallback();
    } else {
        auto *view = new QWebEngineView;
        auto *page = new CreditsPage(view, file);
        view->setPage(page);
        window.setCentralWidget(view);
        QObject::connect(view, &QWebEngineView::titleChanged, &window, &QWidget::setWindowTitle);
        QObject::connect(view, &QWebEngineView::loadFinished, &window, [=](bool ok) {
            if (!ok && view->url().isEmpty()) fallback();
        });
        QObject::connect(page, &QWebEnginePage::renderProcessTerminated, &window,
                         [=](QWebEnginePage::RenderProcessTerminationStatus status, int) {
                             if (status != QWebEnginePage::NormalTerminationStatus) fallback();
                         });
        view->setUrl(url);
    }
    fit(window, 960, 720);
    window.show();
    return app.exec();
}
