#include "school_style.hpp"
#include "view.hpp"
#include <QClipboard>
#include <QComboBox>
#include <QDesktopServices>
#include <QDialog>
#include <QDir>
#include <QFile>
#include <QHBoxLayout>
#include <QJSEngine>
#include <QKeyEvent>
#include <QLabel>
#include <QLineEdit>
#include <QMainWindow>
#include <QPainter>
#include <QPainterPath>
#include <QPushButton>
#include <QResizeEvent>
#include <QScrollBar>
#include <QSplitter>
#include <QStatusBar>
#include <QStyle>
#include <QTextBlock>
#include <QTextBrowser>
#include <QTreeWidget>
#include <QVariantAnimation>
#include <cmath>

class LessonBrowser final : public QTextBrowser {
    QStringList roots;

  public:
    LessonBrowser(QString assets, QString web) {
        for (auto path : {assets, web}) {
            auto dir = QDir(path).canonicalPath();
            if (!dir.isEmpty())
                roots << dir + '/';
        }
        setOpenLinks(false);
        setFont(QFont("Nunito", 12));
        document()->setDefaultStyleSheet(DOCUMENT_STYLE);
        document()->setDocumentMargin(24);
    }
    QVariant loadResource(int type, const QUrl &url) override {
        if (url.isLocalFile()) {
            auto path = QFileInfo(url.toLocalFile()).canonicalFilePath();
            for (const auto &root : roots)
                if (path.startsWith(root))
                    return QTextBrowser::loadResource(type, url);
        }
        return {};
    }
};

class RippleButton final : public QPushButton {
    QVariantAnimation wave;
    QPointF origin, pointer;
    bool pointing = false;

  public:
    explicit RippleButton(const QString &label) : QPushButton(label) {
        wave.setDuration(200);
        wave.setStartValue(0.);
        wave.setEndValue(1.);
        connect(&wave, &QVariantAnimation::valueChanged, this, [this] { update(); });
        connect(this, &QPushButton::pressed, this, [this] {
            if (qgetenv("FURROS_REDUCED_MOTION") == "1" ||
                !style()->styleHint(QStyle::SH_Widget_Animate, nullptr, this))
                return;
            origin = pointing ? pointer : QRectF(rect()).center();
            wave.stop();
            wave.start();
        });
    }
    void mousePressEvent(QMouseEvent *e) override {
        pointer = e->position();
        pointing = true;
        QPushButton::mousePressEvent(e);
        pointing = false;
    }
    void paintEvent(QPaintEvent *e) override {
        QPushButton::paintEvent(e);
        if (wave.state() != QVariantAnimation::Running)
            return;
        auto t = wave.currentValue().toReal();
        auto radius = std::hypot(qMax(origin.x(), width() - origin.x()),
                                 qMax(origin.y(), height() - origin.y()));
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QPainterPath clip;
        clip.addRoundedRect(QRectF(rect()).adjusted(1, 1, -1, -1), 4, 4);
        p.setClipPath(clip);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor(255, 236, 236, qRound(60 * (1 - t))));
        p.translate(origin);
        auto scale = 1 - (1 - t) * (1 - t);
        p.scale(scale, scale);
        p.drawEllipse(QPointF(), radius, radius);
    }
};

class Terminal final : public QDialog {
    Q_OBJECT
    QLineEdit *input = new QLineEdit;
    QLabel *prompt = new QLabel;
    QTextEdit *tasks = new QTextEdit;
    QLabel *message = new QLabel;
    QTextEdit *output = new QTextEdit;
    QJsonArray goals;
    QJSValue session;

    QJSValue call(const QString &method, const QJSValueList &args = {}) {
        auto result = session.property(method).call(args);
        if (result.isError())
            message->setText(result.toString());
        return result;
    }
    bool eventFilter(QObject *watched, QEvent *event) override {
        if (watched != input || event->type() != QEvent::KeyPress)
            return QDialog::eventFilter(watched, event);
        auto *e = static_cast<QKeyEvent *>(event);
        const auto key = e->key();
        if (e->modifiers() == Qt::NoModifier) {
            if (key == Qt::Key_Tab || key == Qt::Key_Up || key == Qt::Key_Down) {
                auto result = key == Qt::Key_Tab
                                  ? call("complete", {input->text()})
                                  : call("history", {key == Qt::Key_Up ? -1 : 1, input->text()});
                input->setText(result.toString());
                return true;
            }
        } else if (e->modifiers() == Qt::ControlModifier) {
            if (key == Qt::Key_C && !input->hasSelectedText()) {
                call("cancel", {input->text()});
                input->clear();
                return true;
            }
            if (key == Qt::Key_L) {
                output->clear();
                return true;
            }
        }
        return QDialog::eventFilter(watched, event);
    }

  public:
    Terminal(QWidget *owner, QJSEngine &js, QJSValue factory, const QJsonObject &content,
             const QString &language, const QString &exercise)
        : QDialog(owner), goals(content.value("missions").toObject().value(exercise).toArray()) {
        auto term = content.value("term").toObject();
        setWindowTitle(term.value("title").toString());
        fit(*this, 800, 640);
        auto *layout = new QVBoxLayout(this);
        layout->addWidget(new QLabel(term.value("missionsTitle").toString()));
        tasks->setReadOnly(true);
        tasks->setFrameShape(QFrame::NoFrame);
        tasks->setAccessibleName(term.value("missionsTitle").toString());
        layout->addWidget(tasks, 4);
        output->setReadOnly(true);
        output->setFont(QFont("JetBrains Mono", 10));
        output->document()->setMaximumBlockCount(1200);
        layout->addWidget(output, 5);
        auto *line = new QHBoxLayout;
        prompt->setTextFormat(Qt::PlainText);
        input->setAccessibleName(term.value("inputLabel").toString());
        input->setMaxLength(4096);
        prompt->setMaximumWidth(qMax(110, width() / 3));
        line->addWidget(prompt);
        line->addWidget(input, 1);
        layout->addLayout(line);
        auto *footer = new QHBoxLayout;
        auto *reset = new RippleButton(term.value("reset").toString());
        reset->setAutoDefault(false);
        footer->addWidget(reset);
        message->setWordWrap(true);
        footer->addWidget(message, 1);
        layout->addLayout(footer);
        connect(reset, &QPushButton::clicked, this, [this] {
            input->clear();
            message->clear();
            call("reset");
            input->setFocus();
        });
        QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);
        session = factory.call({exercise, language, js.newQObject(this)});
        if (session.isError())
            message->setText(session.toString());
        input->installEventFilter(this);
        connect(input, &QLineEdit::returnPressed, this, [this] {
            auto line = input->text();
            input->clear();
            call("run", {line});
        });
        input->setFocus();
    }
  public slots:
    void write(const QString &text, const QString &kind) {
        auto cursor = output->textCursor();
        cursor.movePosition(QTextCursor::End);
        const QMap<QString, QString> colors = {
            {"c-ok", "#78e6a0"}, {"c-err", "#ff8088"}, {"c-acc", "#ff8cbe"}, {"c-dim", "#c8aab4"}};
        QString value = kind == "html" ? text : text.toHtmlEscaped();
        cursor.insertHtml("<span style=\"color:" + colors.value(kind, "#ffecec") + "\">" +
                          value.replace("\n", "<br>") + "</span><br>");
        output->setTextCursor(cursor);
        output->ensureCursorVisible();
    }
    void clear() { output->clear(); }
    void updatePrompt(const QString &text, bool password, int mission) {
        prompt->setToolTip(text);
        prompt->setText(
            prompt->fontMetrics().elidedText(text, Qt::ElideMiddle, prompt->maximumWidth()));
        input->setEchoMode(password ? QLineEdit::Password : QLineEdit::Normal);
        QString html;
        for (int i = 0; i < goals.size(); ++i) {
            html +=
                "<p style=\"margin:0 0 6px 0;color:" + QString(i < mission ? "#78e6a0" : "#ffecec") +
                "\">" + (i < mission ? QString("✓") : QString::number(i + 1) + ".") + " " +
                goals[i].toString() + "</p>";
        }
        tasks->setHtml(html);
        const auto block = tasks->document()->findBlockByNumber(qMin(mission, int(goals.size()) - 1));
        if (block.isValid()) {
            tasks->setTextCursor(QTextCursor(block));
            tasks->ensureCursorVisible();
        }
    }
    void notice(const QString &text) { message->setText(text); }
};

class Reader final : public QMainWindow {
    Callbacks send;
    QJSEngine engine;
    QJSValue practice;
    const QString web;
    QJsonObject keys, course;
    QHash<QString, QJsonObject> languages;
    QComboBox *language = new QComboBox;
    QLabel *brand = new QLabel;
    QLabel *progress = new QLabel;
    QTreeWidget *tree = new QTreeWidget;
    LessonBrowser *reader = nullptr;
    QSplitter *splitter = new QSplitter;
    QPushButton *chapters = new QPushButton;
    QString chapterLabel;
    bool compact = false;

    void showContents(bool open) {
        tree->setVisible(!compact || open);
        reader->setVisible(!compact || !open);
        if (!compact)
            splitter->setSizes({255, 850});
        if (isVisible()) {
            if (open)
                tree->setFocus();
            else
                reader->setFocus();
        }
    }

    void updateLayout() {
        const bool narrow = width() < 850;
        const auto text =
            width() < 560 ? QStringLiteral("☰") : QStringLiteral("☰  ") + chapterLabel;
        chapters->setText(text);
        chapters->setShortcut(QKeySequence(Qt::Key_F6));
        reader->document()->setDocumentMargin(width() < 720 ? 8 : 24);
        if (compact == narrow)
            return;
        compact = narrow;
        brand->setVisible(!compact);
        chapters->setVisible(compact);
        chapters->setChecked(false);
        showContents(false);
    }

    void resizeEvent(QResizeEvent *event) override {
        QMainWindow::resizeEvent(event);
        if (reader)
            updateLayout();
    }

    void chooseChapter(QTreeWidgetItem *item) {
        if (!compact || !item || !chapters->isChecked())
            return;
        auto page = item->data(0, Qt::UserRole).toString();
        // Rebuild the tree after Qt has finished processing this item.
        QTimer::singleShot(0, this, [this, page] {
            if (!chapters->isChecked())
                return;
            chapters->setChecked(false);
            apply(send("page", {{"page", page}}));
        });
    }

    QJSValue evaluate(const QString &source, const QString &file = {}) {
        auto result = engine.evaluate(source, file);
        if (result.isError())
            qWarning() << file << result.property("lineNumber").toInt() << result.toString();
        return result;
    }
    bool runFile(const QString &path) {
        QFile input(web + "/" + path);
        if (!input.open(QIODevice::ReadOnly))
            return false;
        return !evaluate(QString::fromUtf8(input.readAll()), input.fileName()).isError();
    }
    QJsonObject object(const QString &name) {
        return QJsonDocument::fromVariant(evaluate(name).toVariant()).object();
    }
    bool load() {
        const QString lang = language->currentData().toString();
        if (!languages.contains(lang)) {
            const QString dir = "content/" + lang;
            if (!runFile(dir + ".js") || !runFile(dir + ".levels.js"))
                return false;
            languages[lang] = object("window.CONTENT." + lang);
        }
        course = languages[lang];
        auto response = send("load", {{"lang", lang}, {"content", course}, {"keys", keys}});
        if (response.contains("error"))
            return false;
        apply(response);
        return true;
    }

    void openPractice(const QJsonObject &event) {
        if (!practice.isCallable()) {
            if (!runFile("terminal.js"))
                return;
            practice = evaluate("(exercise, language, output) => "
                                "window.FurrTerminal.session(exercise, window.CONTENT[language],"
                                "(text, kind) => output.write(text, kind || ''),"
                                "() => output.clear(), (...args) => output.updatePrompt(...args), "
                                "text => output.notice(text))");
        }
        Terminal terminal(this, engine, practice, course, event.value("language").toString(),
                          event.value("exercise").toString());
        terminal.exec();
    }

    static void external(const QUrl &url) {
        if (url.scheme() == "https" || url.scheme() == "http" || url.scheme() == "mailto")
            QDesktopServices::openUrl(url);
    }
    void rebuild(const QJsonArray &nodes, const QString &page) {
        QSet<QString> expanded;
        for (int i = 0; i < tree->topLevelItemCount(); ++i) {
            auto *item = tree->topLevelItem(i);
            if (item->isExpanded())
                expanded.insert(item->data(0, Qt::UserRole).toString());
        }
        const QSignalBlocker block(tree);
        tree->clear();
        auto fill = [&](QTreeWidgetItem *item, const QJsonObject &node) {
            auto id = node.value("page").toString();
            auto label = node.value("text").toString();
            item->setText(0, label);
            item->setData(0, Qt::UserRole, id);
            item->setToolTip(0, label);
            if (page == id)
                tree->setCurrentItem(item);
        };
        for (const auto &value : nodes) {
            auto node = value.toObject();
            auto *item = new QTreeWidgetItem(tree);
            fill(item, node);
            for (const auto &child : node.value("children").toArray())
                fill(new QTreeWidgetItem(item), child.toObject());
            item->setExpanded(node.value("open").toBool() ||
                              expanded.contains(node.value("page").toString()));
        }
    }

    void apply(const QJsonObject &r) {
        auto value = [&](const char *key) { return r.value(key).toString(); };
        if (r.contains("clipboard"))
            QApplication::clipboard()->setText(value("clipboard"));
        if (r.contains("exercise"))
            openPractice(r);
        if (r.contains("external"))
            external(QUrl(value("external")));
        if (!value("notice").isEmpty())
            statusBar()->showMessage(value("notice"), r.value("ms").toInt());
        if (!r.contains("html"))
            return;
        setWindowTitle(value("title") + " · FurrOS");
        brand->setText(value("title"));
        chapterLabel = value("chapters");
        tree->setAccessibleName(chapterLabel);
        chapters->setAccessibleName(chapterLabel);
        chapters->setToolTip(chapterLabel + " (F6)");
        updateLayout();
        language->setAccessibleName(value("language"));
        progress->setText(value("progress"));
        int y = r.value("scroll").toBool() ? reader->verticalScrollBar()->value() : 0;
        reader->setHtml(value("html"));
        reader->verticalScrollBar()->setValue(y);
        rebuild(r.value("tree").toArray(), value("current"));
    }

  public:
    bool ready = false;
    Reader(Callbacks callbacks, const QJsonObject &config)
        : send(callbacks), web(config.value("web").toString()) {
        evaluate("var window = {};");
        if (!runFile("keys.js"))
            return;
        keys = object("window.FURROS_KEYS");
        setStyleSheet(STYLE);
        auto assets = config.value("assets").toString();
        setWindowIcon(QIcon(assets + "/furros-logo.png"));
        resize(1130, 770);
        auto *root = new QWidget;
        root->setObjectName("school");
        auto *layout = new QVBoxLayout(root);
        layout->setContentsMargins(14, 14, 14, 10);
        auto *header = new QHBoxLayout;
        brand->setObjectName("brand");
        header->addWidget(brand);
        chapters->setCheckable(true);
        chapters->hide();
        header->addWidget(chapters);
        connect(chapters, &QPushButton::toggled, this, &Reader::showContents);
        header->addStretch();
        header->addWidget(progress);
        language->addItem("Русский", "ru");
        language->addItem("English", "en");
        language->addItem("Polski", "pl");
        language->addItem("Español", "es");
        language->addItem("Deutsch", "de");
        language->setCurrentIndex(language->findData(config.value("lang").toString()));
        connect(language, &QComboBox::currentIndexChanged, this, [this] {
            if (!load())
                statusBar()->showMessage("Could not read the selected lessons.", 4000);
        });
        header->addWidget(language);
        layout->addLayout(header);
        tree->setHeaderHidden(true);
        tree->setMinimumWidth(180);
        connect(tree, &QTreeWidget::currentItemChanged, this, [this](QTreeWidgetItem *item) {
            if (!compact && item)
                apply(send("page", {{"page", item->data(0, Qt::UserRole).toString()}}));
        });
        connect(tree, &QTreeWidget::itemClicked, this, &Reader::chooseChapter);
        connect(tree, &QTreeWidget::itemActivated, this, &Reader::chooseChapter);
        splitter->setChildrenCollapsible(false);
        splitter->addWidget(tree);
        reader = new LessonBrowser(assets, web);
        connect(reader, &QTextBrowser::anchorClicked, this, [this](const QUrl &url) {
            if (url.scheme() != "action") {
                external(url);
                return;
            }
            bool valid = false;
            int index = url.path().toInt(&valid);
            if (valid && index >= 0)
                apply(send("action", {{"index", index}}));
        });
        splitter->addWidget(reader);
        splitter->setStretchFactor(1, 1);
        splitter->setSizes({255, 850});
        layout->addWidget(splitter, 1);
        setCentralWidget(root);
        ready = load();
    }
};

extern "C" int school_reader(Callbacks send) {
    int argc = 1;
    char name[] = "furros-academy";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setApplicationName(name);
    app.setDesktopFileName(name);
    send.listen(app);
    const auto config = send("boot");
    Reader school(send, config);
    if (!school.ready) {
        qWarning("furros-academy: could not read lessons");
        return 1;
    }
    fit(school, 1130, 770);
    school.show();
    const auto path = config.value("screenshot").toString();
    if (!path.isEmpty())
        QTimer::singleShot(500, &school, [&] { app.exit(school.grab().save(path) ? 0 : 1); });
    return app.exec();
}
#include "reader.moc"
