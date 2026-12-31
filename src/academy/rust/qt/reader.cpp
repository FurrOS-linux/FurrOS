#include "school_style.hpp"
#include "school_home.hpp"
#include <QStackedWidget>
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
#include <QStyledItemDelegate>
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

// Reserve room for the badge and the scrollbar before measuring a chapter.
// The standard tree delegate measures a single line even with wordWrap set.
class ChapterDelegate final : public QStyledItemDelegate {
    QTreeWidget *tree;

  public:
    explicit ChapterDelegate(QTreeWidget *tree) : QStyledItemDelegate(tree), tree(tree) {}
    QSize sizeHint(const QStyleOptionViewItem &, const QModelIndex &index) const override {
        const int width = qMax(100, tree->width() - 64);
        const auto text = index.data().toString();
        const int lines = QFontMetrics(tree->font())
                              .boundingRect(QRect(0, 0, width, 2048), Qt::TextWordWrap, text)
                              .height();
        return QSize(width + 48, qMax(44, lines + 16));
    }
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
    QLabel *subtitle = new QLabel;
    QLabel *progress = new QLabel;
    QLabel *smallProgress = new QLabel;
    QProgressBar *bar = school::meter();
    QWidget *sidebar = new QWidget;
    QWidget *compactBar = new QWidget;
    QHBoxLayout *portraits = new QHBoxLayout;
    QStackedWidget *pages = new QStackedWidget;
    QScrollArea *landing = new QScrollArea;
    QTreeWidget *tree = new QTreeWidget;
    LessonBrowser *reader = nullptr;
    QPushButton *chapters = new QPushButton;
    QString chapterLabel;
    bool compact = false;

    void showContents(bool open) {
        sidebar->setVisible(!compact || open);
        pages->setVisible(!compact || !open);
        if (isVisible()) {
            if (open)
                tree->setFocus();
            else
                pages->currentWidget()->setFocus();
        }
    }

    void updateLayout() {
        const bool narrow = width() < 850;
        chapters->setText(width() < 560 ? QStringLiteral("☰") : QStringLiteral("☰  ") + chapterLabel);
        chapters->setShortcut(QKeySequence(Qt::Key_F6));
        reader->document()->setDocumentMargin(width() < 720 ? 16 : 30);
        const int side = width() < 1050 ? 240 : 268;
        sidebar->setMinimumWidth(narrow ? 0 : side);
        sidebar->setMaximumWidth(narrow ? QWIDGETSIZE_MAX : side);
        if (compact == narrow)
            return;
        compact = narrow;
        compactBar->setVisible(compact);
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
    void navigate(const QString &page) {
        if (compact) chapters->setChecked(false);
        apply(send("page", {{"page", page}}));
    }

    void rebuild(const QJsonArray &nodes, const QString &page, const QJsonArray &teachers) {
        const QSignalBlocker block(tree);
        auto *scroll = tree->verticalScrollBar();
        const int previous = scroll->value();
        tree->clear();
        // Keep the focus chain stable when a lesson or quiz answer changes.
        QString active;
        for (int i = 0; i < teachers.size(); ++i) {
            const auto v = teachers.at(i).toObject();
            QToolButton *button;
            if (i == portraits->count()) {
                button = new QToolButton;
                button->setObjectName("teacher");
                button->setCursor(Qt::PointingHandCursor);
                button->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
                button->setFixedHeight(52);
                button->setIconSize(QSize(62, 46));
                button->setCheckable(true);
                button->setFocusPolicy(Qt::StrongFocus);
                button->setIcon(QIcon(school::portrait(v, 62, 46)));
                connect(button, &QToolButton::clicked, this, [this, button] {
                    navigate(button->property("page").toString());
                });
                portraits->addWidget(button);
            } else {
                button = static_cast<QToolButton *>(portraits->itemAt(i)->widget());
            }
            button->setProperty("page", v.value("page").toString());
            button->setToolTip(v.value("title").toString() + " · " + v.value("progress").toString());
            button->setAccessibleName(v.value("title").toString());
            button->setChecked(v.value("active").toBool());
            if (button->isChecked()) {
                active = v.value("page").toString();
                bar->setRange(0, qMax(1, v.value("total").toInt()));
                bar->setValue(v.value("done").toInt());
            }
        }
        auto add = [&](const QJsonObject &node, const QString &symbol) {
            auto *item = new QTreeWidgetItem(tree);
            const auto id = node.value("page").toString();
            const auto text = node.value("text").toString();
            item->setText(0, text);
            item->setData(0, Qt::UserRole, id);
            item->setIcon(0, school::badge(symbol, node.value("done").toBool()));
            item->setToolTip(0, text);
            if (id == page) tree->setCurrentItem(item);
        };
        for (const auto &value : nodes) {
            const auto node = value.toObject();
            const auto id = node.value("page").toString();
            if (id.startsWith("level-") && id != active) continue;
            add(node, id == "home" ? "⌂" : id == "keys" ? "⌨" : id == "diploma" ? "✓" : "★");
            int number = 0;
            for (const auto &child : node.value("children").toArray())
                add(child.toObject(), QString::number(++number));
        }
        scroll->setValue(previous);
        if (tree->currentItem()) tree->scrollToItem(tree->currentItem());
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
        if (!r.contains("html") && !r.contains("home"))
            return;
        setWindowTitle(value("title") + " · FurrOS");
        brand->setText(value("title"));
        subtitle->setText(value("subtitle"));
        chapterLabel = value("chapters");
        tree->setAccessibleName(chapterLabel);
        chapters->setAccessibleName(chapterLabel);
        chapters->setToolTip(chapterLabel + " (F6)");
        updateLayout();
        language->setAccessibleName(value("language"));
        progress->setText(value("progress"));
        smallProgress->setText(value("progress"));
        bar->setAccessibleName(value("progress"));
        if (r.contains("home")) {
            if (auto *old = landing->takeWidget()) {
                old->hide();
                old->deleteLater();
            }
            landing->setWidget(new school::Home(
                r, [this](int index) { apply(send("action", {{"index", index}})); },
                [this](const QString &id) { navigate(id); }));
            pages->setCurrentWidget(landing);
            landing->verticalScrollBar()->setValue(0);
        } else {
            pages->setCurrentWidget(reader);
            int y = r.value("scroll").toBool() ? reader->verticalScrollBar()->value() : 0;
            reader->setHtml(value("html"));
            reader->verticalScrollBar()->setValue(y);
        }
        rebuild(r.value("tree").toArray(), value("current"), r.value("teachers").toArray());
    }

  public:
    bool ready = false;
    Reader(Callbacks callbacks, const QJsonObject &config)
        : send(callbacks), web(config.value("web").toString()) {
        evaluate("var window = {};");
        if (!runFile("keys.js"))
            return;
        keys = object("window.FURROS_KEYS");
        auto assets = config.value("assets").toString();
        QFontDatabase::addApplicationFont(assets + "/../fonts/furros/Nunito.ttf");
        setFont(school::font(16, QFont::Medium));
        setStyleSheet(STYLE);
        setWindowIcon(QIcon(assets + "/furros-logo.png"));
        resize(1280, 860);
        auto *root = new QWidget;
        root->setObjectName("school");
        auto *layout = new QVBoxLayout(root);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->setSpacing(0);
        compactBar->setObjectName("compactBar");
        auto *top = new QHBoxLayout(compactBar);
        top->setContentsMargins(13, 6, 14, 6);
        chapters->setCheckable(true);
        top->addWidget(chapters);
        top->addStretch();
        smallProgress->setObjectName("muted");
        smallProgress->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Preferred);
        smallProgress->setWordWrap(true);
        top->addWidget(smallProgress);
        layout->addWidget(compactBar);
        compactBar->hide();
        connect(chapters, &QPushButton::toggled, this, &Reader::showContents);
        auto *panels = new QHBoxLayout;
        panels->setSpacing(0);
        layout->addLayout(panels, 1);
        sidebar->setObjectName("sidebar");
        auto *menu = new QVBoxLayout(sidebar);
        menu->setContentsMargins(13, 19, 14, 13);
        menu->setSpacing(0);
        auto *heading = new QHBoxLayout;
        auto *logo = new QLabel;
        logo->setPixmap(windowIcon().pixmap(45, 45));
        heading->addWidget(logo);
        heading->addSpacing(10);
        auto *titles = new QVBoxLayout;
        brand->setObjectName("brand");
        subtitle->setObjectName("subtitle");
        for (auto *label : {brand, subtitle}) {
            label->setWordWrap(true);
            label->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
            titles->addWidget(label);
        }
        heading->addLayout(titles, 1);
        menu->addLayout(heading);
        menu->addSpacing(16);
        menu->addWidget(bar);
        menu->addSpacing(6);
        progress->setObjectName("muted");
        progress->setWordWrap(true);
        menu->addWidget(progress);
        menu->addSpacing(14);
        portraits->setSpacing(6);
        menu->addLayout(portraits);
        menu->addSpacing(9);
        menu->addWidget(tree, 1);
        menu->addSpacing(9);
        menu->addWidget(language);
        panels->addWidget(sidebar);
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
        tree->setHeaderHidden(true);
        tree->setIconSize(QSize(26, 26));
        tree->setRootIsDecorated(false);
        tree->setIndentation(0);
        tree->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        tree->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
        tree->setItemDelegate(new ChapterDelegate(tree));
        tree->setTextElideMode(Qt::ElideNone);
        tree->setWordWrap(true);
        tree->setMouseTracking(true);
        tree->setCursor(Qt::PointingHandCursor);
        connect(tree, &QTreeWidget::currentItemChanged, this, [this](QTreeWidgetItem *item) {
            if (compact || !item)
                return;
            const auto page = item->data(0, Qt::UserRole).toString();
            // The page rebuild clears the tree. Let Qt dispatch the original event first.
            QTimer::singleShot(0, this, [this, page] {
                auto *selected = tree->currentItem();
                if (!compact && selected && selected->data(0, Qt::UserRole).toString() == page)
                    navigate(page);
            });
        });
        connect(tree, &QTreeWidget::itemClicked, this, &Reader::chooseChapter);
        connect(tree, &QTreeWidget::itemActivated, this, &Reader::chooseChapter);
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
        landing->setWidgetResizable(true);
        landing->setFrameShape(QFrame::NoFrame);
        landing->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        pages->addWidget(landing);
        pages->addWidget(reader);
        panels->addWidget(pages, 1);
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
    fit(school, 1280, 860);
    school.show();
    const auto path = config.value("screenshot").toString();
    if (!path.isEmpty())
        QTimer::singleShot(500, &school, [&] { app.exit(school.grab().save(path) ? 0 : 1); });
    return app.exec();
}
#include "reader.moc"
