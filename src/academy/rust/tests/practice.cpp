// Run the actual practice dialog on a small X11 screen, without a window manager.
#include "../qt/reader.cpp"
#include <QTest>
#include <cstdio>

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    if (argc != 2)
        return 2;
    const auto frame = app.primaryScreen()->availableGeometry();
    QJSEngine js;
    js.evaluate("var window = {};");
    const auto load = [&](QString name) {
        QFile file(QString::fromLocal8Bit(argv[1]) + "/" + name);
        return file.open(QIODevice::ReadOnly) &&
               !js.evaluate(QString::fromUtf8(file.readAll()), name).isError();
    };
    if (!load("terminal.js"))
        return 3;
    auto practice = js.evaluate("(exercise, lang, out) => window.FurrTerminal.session("
                                "exercise, window.CONTENT[lang],"
                                "(text, kind) => out.write(text, kind || ''), () => out.clear(),"
                                "(...args) => out.updatePrompt(...args), text => out.notice(text))");
    for (QString lang : {"en", "ru", "pl", "es", "de"}) {
        const auto path = "content/" + lang;
        if (!load(path + ".js") || !load(path + ".levels.js"))
            return 4;
        const auto data = js.evaluate("window.CONTENT." + lang).toVariant();
        for (QString lesson : {"basics", "packages"}) {
            Terminal dialog(nullptr, js, practice, QJsonObject::fromVariantMap(data.toMap()), lang,
                            lesson);
            dialog.show();
            app.processEvents();
            auto *input = dialog.findChild<QLineEdit *>();
            auto *reset = dialog.findChild<QPushButton *>();
            if (!input || !reset)
                return 5;
            auto visible = [&](QWidget *widget) {
                QRect rect(widget->mapToGlobal(QPoint()), widget->size());
                std::printf(" %d,%d,%d,%d", rect.x(), rect.y(), rect.width(), rect.height());
                return widget->isVisible() && frame.contains(rect);
            };
            auto check = [&]() {
                app.processEvents();
                std::printf("%dx%d %s %s", frame.width(), frame.height(), qPrintable(lang),
                            qPrintable(lesson));
                bool ok = visible(&dialog) && visible(input) && visible(reset);
                std::puts(ok ? " OK" : " OFFSCREEN");
                return ok;
            };
            if (!check())
                return 6;
            QTest::keyClicks(input, "pwd");
            QTest::keyClick(input, Qt::Key_Return);
            if (!input->text().isEmpty() || !check())
                return 7;
            QTest::keyClick(input, Qt::Key_Up);
            if (input->text() != "pwd")
                return 8;
            QTest::mouseClick(reset, Qt::LeftButton);
            if (!input->text().isEmpty() || !check())
                return 9;
            if (qEnvironmentVariableIsSet("PRACTICE_SHOTS")) {
                auto where = qEnvironmentVariable("PRACTICE_SHOTS");
                dialog.grab().save(where + "/" + QString::number(frame.width()) + "-" + lang + "-" +
                                   lesson + ".png");
            }
        }
    }
    return 0;
}
