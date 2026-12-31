// Load the bundled course, including the actual progress and navigation handlers.
#include <QApplication>
#include <QFileInfo>
#include <QTimer>
#include <cstdio>
#include <QUrl>
#include <QWebEnginePage>
#include <QWebEngineProfile>
#include <QWebEngineScript>
#include <QWebEngineScriptCollection>
#include <QWebEngineSettings>
#include <QWebEngineView>

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    bool passed = false;
    if (argc != 2)
        return 2;
    const auto path = QFileInfo(QString::fromLocal8Bit(argv[1]) + "/index.html").canonicalFilePath();
    if (path.isEmpty())
        return 3;
    QWebEngineProfile profile; // off the record
    QWebEngineView view(&profile);
    view.settings()->setAttribute(QWebEngineSettings::LocalContentCanAccessRemoteUrls, false);
    view.resize(640, 444);
    QWebEngineScript initial;
    initial.setInjectionPoint(QWebEngineScript::DocumentCreation);
    initial.setWorldId(QWebEngineScript::MainWorld);
    initial.setSourceCode(R"js(
        localStorage.setItem("furros-academy-v1", JSON.stringify({
            lang:"de", done:{hello:true}, quiz:{hello:{0:true}}
        }));
        window.furrosSavedProgress = {lang:"pl", level:"lapa", done:{}, quiz:{}, resetAt:23};
    )js");
    view.page()->scripts().insert(initial);
    QObject::connect(&view, &QWebEngineView::loadFinished, &app, [&](bool ok) {
        if (!ok) {
            app.exit(4);
            return;
        }
        view.page()->runJavaScript(R"js(
            (() => {
                const state = () => JSON.parse(localStorage.getItem("furros-academy-v1"));
                const byId = id => document.getElementById(id);
                const menu = byId("contents");
                const main = byId("main");
                const lang = byId("lang");
                if (state().done.hello || state().quiz.hello || state().resetAt !== 23) return "stale";
                if (lang.value !== "pl" || document.documentElement.lang !== "pl") return "fallback";
                if (!menu.offsetWidth || !main.offsetWidth || lang.offsetWidth) return "narrow";
                menu.click();
                if (main.offsetWidth || !lang.offsetWidth) return "nav";
                lang.value = "es";
                lang.dispatchEvent(new Event("change"));
                if (state().lang !== "es" || !main.offsetWidth) return "selection";
                menu.click();
                document.querySelectorAll(".ch")[2].click();
                if (state().last !== "hello") return "lesson";
                const question = window.CONTENT.es.chapters[0].quiz[0];
                const answer = [...document.querySelectorAll(".opt")].find(el => el.textContent === question.a[question.ok]);
                answer.click();
                if (!state().quiz.hello[0]) return "answer";
                menu.click();
                document.querySelector(".ch").click();
                const reset = () => [...main.querySelectorAll("button")].find(el => el.textContent.includes("↺")).click();
                reset();
                if (!state().quiz.hello[0]) return "first click";
                reset();
                if (state().quiz.hello || state().resetAt === 23 || state().lang !== "es") return "second click";
                return "OK";
            })()
        )js",
                                   [&](const QVariant &result) {
                                       passed = result.toString() == "OK";
                                       std::fprintf(stderr, "WebEngine lessons %s\n",
                                                    qPrintable(result.toString()));
                                       app.exit(passed ? 0 : 5);
                                   });
    });
    QTimer::singleShot(20000, &app, [&] { app.exit(6); });
    view.show();
    auto url = QUrl::fromLocalFile(path);
    url.setQuery("lang=en");
    view.setUrl(url);
    const int result = app.exec();
    return result || passed ? result : 7;
}
