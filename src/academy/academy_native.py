"""Native Qt readers for the FurrOS lessons and practice terminal."""

import json
import os
import random
from html import escape
from pathlib import Path
from time import monotonic, time_ns

from PySide6.QtCore import QEvent, QIODevice, QObject, QPointF, QRectF, QSaveFile, Qt, QUrl, QVariantAnimation, Slot
from PySide6.QtGui import QColor, QDesktopServices, QFont, QIcon, QKeyEvent, QPainter, QPainterPath, QTextCursor
from PySide6.QtQml import QJSEngine
from PySide6.QtWidgets import (
    QApplication, QComboBox, QDialog, QHBoxLayout, QLabel, QLineEdit, QMainWindow,
    QPushButton, QSplitter, QStyle, QTextBrowser, QTextEdit, QTreeWidget,
    QTreeWidgetItem, QVBoxLayout, QWidget,
)

LANGUAGES = {"ru": "Русский", "en": "English", "pl": "Polski", "es": "Español", "de": "Deutsch"}
LEVELS = ("lapa", "pixie", "danyok")
USER_ROLE = Qt.ItemDataRole.UserRole
QUICK_ACTIONS = {
    "update": "furros-update",
    "drivers": "furros-drivers",
    "snapshots": "btrfs-assistant-launcher",
    "firewall": "sudo ufw status verbose",
    "discord": "https://discord.gg/ZA3GuBYKwG",
    "telegram": "https://t.me/FurrOS_Linux",
}
STYLE = """
QMainWindow, QDialog, QWidget#school, QTextBrowser, QTextEdit { background: #1e1218; color: #ffecec; }
QTreeWidget { background: #2a1a22; color: #ffecec; border: 1px solid #553241; border-radius: 8px; }
QTreeWidget::item { padding: 6px 2px; min-height: 18px; }
QTreeWidget::item:selected, QComboBox QAbstractItemView::item:selected { background: #6b304d; color: #fff1f6; }
QTextBrowser { border: 1px solid #553241; border-radius: 8px; padding: 8px; }
QLabel, QStatusBar { color: #ffecec; }
QLabel#brand { font-size: 23px; font-weight: bold; color: #ff8cbe; }
QLineEdit, QComboBox, QPushButton { background: #3a2430; color: #ffecec; padding: 6px 10px;
                                   border: 1px solid #6b304d; border-radius: 5px; }
QComboBox QAbstractItemView { background: #3a2430; color: #ffecec; }
QPushButton:focus, QComboBox:focus, QLineEdit:focus { border-color: #7ff0f0; }
QPushButton:hover { background: #593247; }
QScrollBar:vertical { width: 10px; background: #2a1a22; margin: 0; }
QScrollBar::handle:vertical { min-height: 28px; background: #75445d; border-radius: 4px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
"""
DOCUMENT_STYLE = """
body { color: #ffecec; } a { color: #7ff0f0; } h1 { color: #ff8cbe; font-size: 24pt; }
h2 { color: #ffbbd9; margin-top: 21px; } th { background-color: #3a2430; }
pre { background-color: #2a1a22; white-space: pre-wrap; }
.dim { color: #c8aab4; }
"""


def read_progress(path):
    try:
        state = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        state = {}
    if not isinstance(state, dict):
        state = {}
    for key in ("done", "quiz"):
        if not isinstance(state.get(key), dict):
            state[key] = {}
    return state


class Course:
    def __init__(self, web):
        self.web = web
        self.engine = QJSEngine()
        self.evaluate("var window = {};")
        self.run_file("keys.js")
        self.keys = self.evaluate("window.FURROS_KEYS").toVariant()
        self.contents = {}
        self.practice_factory = None

    def evaluate(self, script, filename=""):
        value = self.engine.evaluate(script, filename)
        if value.isError():
            raise ValueError(f"{filename}:{value.property('lineNumber').toInt()}: {value.toString()}")
        return value

    def run_file(self, relative):
        path = self.web / relative
        self.evaluate(path.read_text(encoding="utf-8"), str(path))

    def load(self, language):
        if language not in self.contents:
            self.run_file(f"content/{language}.js")
            self.run_file(f"content/{language}.levels.js")
            self.contents[language] = self.evaluate(f"window.CONTENT.{language}").toVariant()
        return self.contents[language]

    def practice(self, exercise, language, bridge):
        if self.practice_factory is None:
            self.run_file("terminal.js")
            self.practice_factory = self.evaluate(
                "(exercise, language, output) => window.FurrTerminal.session(exercise, window.CONTENT[language],"
                "(text, kind) => output.write(text, kind || ''),"
                "() => output.clear(), (...args) => output.update(...args), text => output.notice(text))"
            )
        engine = self.engine
        session = self.practice_factory.call([
            engine.toScriptValue(exercise), engine.toScriptValue(language), engine.newQObject(bridge),
        ])
        if session.isError():
            raise ValueError(session.toString())
        return session


class LessonBrowser(QTextBrowser):
    """Render bundled documents and prevent resource loads outside the supplied directories."""

    def __init__(self, roots):
        super().__init__()
        self.roots = tuple(root.resolve() for root in roots)
        self.setOpenLinks(False)
        self.setFont(QFont("Nunito", 12))
        self.document().setDefaultStyleSheet(DOCUMENT_STYLE)
        self.document().setDocumentMargin(24)

    def loadResource(self, kind, url):
        if url.isLocalFile():
            path = Path(url.toLocalFile()).resolve()
            if any(path.is_relative_to(root) for root in self.roots):
                return super().loadResource(kind, url)
        return None


class TerminalInput(QLineEdit):
    def __init__(self, dialog):
        super().__init__()
        self.dialog = dialog

    def event(self, event):
        if isinstance(event, QKeyEvent) and event.type() == QEvent.Type.KeyPress:
            value = self.text()
            if event.modifiers() == Qt.KeyboardModifier.NoModifier:
                if event.key() in (Qt.Key.Key_Tab, Qt.Key.Key_Up, Qt.Key.Key_Down):
                    if event.key() == Qt.Key.Key_Tab:
                        result = self.dialog.call("complete", value)
                    else:
                        result = self.dialog.call("history", -1 if event.key() == Qt.Key.Key_Up else 1, value)
                    self.setText(result.toString())
                    return True
            if event.modifiers() == Qt.KeyboardModifier.ControlModifier:
                if event.key() == Qt.Key.Key_C and not self.hasSelectedText():
                    self.dialog.call("cancel", value)
                    self.clear()
                    return True
                if event.key() == Qt.Key.Key_L:
                    self.dialog.clear_output()
                    return True
        return super().event(event)


class TerminalBridge(QObject):
    def __init__(self, dialog):
        super().__init__(dialog)
        self.dialog = dialog

    @Slot(str, str)
    def write(self, text, kind):
        cursor = self.dialog.output.textCursor()
        cursor.movePosition(QTextCursor.MoveOperation.End)
        colors = {"c-ok": "#78e6a0", "c-err": "#ff8088", "c-acc": "#ff8cbe", "c-dim": "#c8aab4"}
        output = text if kind == "html" else escape(text)
        color = colors.get(kind, "#ffecec")
        cursor.insertHtml(f'<span style="color:{color}">{output.replace(chr(10), "<br>")}</span><br>')
        self.dialog.output.setTextCursor(cursor)
        self.dialog.output.ensureCursorVisible()

    @Slot()
    def clear(self):
        self.dialog.clear_output()

    @Slot(str, bool, int)
    def update(self, prompt, password, mission):
        self.dialog.prompt.setText(prompt)
        self.dialog.input.setEchoMode(QLineEdit.EchoMode.Password if password else QLineEdit.EchoMode.Normal)
        self.dialog.missions.setText("".join(
            f'<p style="color:{("#78e6a0" if index < mission else "#ffecec")}">'
            f'{("✓" if index < mission else f"{index + 1}.")} {text}</p>'
            for index, text in enumerate(self.dialog.mission_text)
        ))

    @Slot(str)
    def notice(self, text):
        self.dialog.notice.setText(text)


class RippleButton(QPushButton):
    """Press feedback for lesson actions. Navigation stays a plain QTreeWidget."""

    def __init__(self, label):
        super().__init__(label)
        self.wave = QVariantAnimation(self)
        self.wave.setDuration(200)
        self.wave.setStartValue(0.0)
        self.wave.setEndValue(1.0)
        self.wave.valueChanged.connect(lambda _: self.update())
        self.origin = self.pointer = None
        self.pressed.connect(self.start_wave)

    def mousePressEvent(self, event):
        self.pointer = event.position()
        super().mousePressEvent(event)
        self.pointer = None

    def start_wave(self):
        if os.getenv("FURROS_REDUCED_MOTION") == "1" or not self.style().styleHint(
                QStyle.StyleHint.SH_Widget_Animate, None, self):
            return
        self.origin = self.pointer if self.pointer is not None else QRectF(self.rect()).center()
        self.wave.stop()
        self.wave.start()

    def paintEvent(self, event):
        super().paintEvent(event)
        if self.origin is None or self.wave.state() != QVariantAnimation.State.Running:
            return
        t = self.wave.currentValue()
        x, y = self.origin.x(), self.origin.y()
        radius = (max(x, self.width() - x) ** 2 + max(y, self.height() - y) ** 2) ** 0.5
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        clip = QPainterPath()
        clip.addRoundedRect(QRectF(self.rect()).adjusted(1, 1, -1, -1), 4, 4)
        painter.setClipPath(clip)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(255, 236, 236, round(60 * (1 - t))))
        painter.translate(self.origin)
        scale = 1 - (1 - t) ** 2
        painter.scale(scale, scale)
        painter.drawEllipse(QPointF(), radius, radius)
        painter.end()


class PracticeTerminal(QDialog):
    def __init__(self, parent, course, language, exercise):
        super().__init__(parent)
        content = course.load(language)
        term = content["term"]
        self.mission_text = content.get("missions", {}).get(exercise, [])
        self.setWindowTitle(term["title"])
        self.resize(800, 640)
        layout = QVBoxLayout(self)
        layout.addWidget(QLabel(term["missionsTitle"]))
        self.missions = QLabel()
        self.missions.setWordWrap(True)
        layout.addWidget(self.missions)
        self.output = QTextEdit()
        self.output.setReadOnly(True)
        self.output.setFont(QFont("JetBrains Mono", 10))
        self.output.document().setMaximumBlockCount(1200)
        layout.addWidget(self.output, 1)
        line = QHBoxLayout()
        self.prompt = QLabel()
        self.prompt.setTextFormat(Qt.TextFormat.PlainText)
        self.input = TerminalInput(self)
        self.input.setAccessibleName(term["inputLabel"])
        self.input.setMaxLength(4096)
        line.addWidget(self.prompt)
        line.addWidget(self.input, 1)
        layout.addLayout(line)
        self.notice = QLabel()
        layout.addWidget(self.notice)
        reset = RippleButton(term["reset"])
        reset.setAutoDefault(False)
        reset.clicked.connect(self.reset)
        layout.addWidget(reset, alignment=Qt.AlignmentFlag.AlignLeft)
        self.bridge = TerminalBridge(self)
        self.course = course
        self.shell = course.practice(exercise, language, self.bridge)
        self.input.returnPressed.connect(self.submit)
        self.input.setFocus()

    def call(self, method, *args):
        engine = self.course.engine
        result = self.shell.property(method).call([engine.toScriptValue(arg) for arg in args])
        if result.isError():
            self.notice.setText(result.toString())
        return result

    def clear_output(self):
        self.output.clear()

    def reset(self):
        self.input.clear()
        self.notice.clear()
        self.call("reset")
        self.input.setFocus()

    def submit(self):
        value = self.input.text()
        self.input.clear()
        self.call("run", value)


class School(QMainWindow):
    def __init__(self, web, assets, progress_file, language, desktop, terminal, mode=""):
        super().__init__()
        self.web, self.assets, self.progress_file = web, assets, progress_file
        self.desktop, self.terminal = desktop, terminal
        self.course = Course(web)
        self.state = read_progress(progress_file)
        self.language = next(value for value in (self.state.get("lang"), language, "en") if value in LANGUAGES)
        self.level = self.state.get("level") if self.state.get("level") in LEVELS else "lapa"
        self.key_desktop = desktop if desktop in self.course.keys else "kde"
        self.feedback = {}
        self.reset_at = 0.0
        self.setStyleSheet(STYLE)
        self.setWindowIcon(QIcon(str(assets / "furros-logo.png")))
        self.resize(1130, 770)

        root = QWidget(objectName="school")
        layout = QVBoxLayout(root)
        layout.setContentsMargins(14, 14, 14, 10)
        header = QHBoxLayout()
        self.brand = QLabel(objectName="brand")
        header.addWidget(self.brand)
        header.addStretch()
        self.progress = QLabel()
        header.addWidget(self.progress)
        self.languages = QComboBox()
        for code, name in LANGUAGES.items():
            self.languages.addItem(name, code)
        self.languages.setCurrentIndex(self.languages.findData(self.language))
        self.languages.currentIndexChanged.connect(self.change_language)
        header.addWidget(self.languages)
        layout.addLayout(header)

        splitter = QSplitter()
        self.tree = QTreeWidget()
        self.tree.setHeaderHidden(True)
        self.tree.setMinimumWidth(180)
        self.tree.currentItemChanged.connect(self.select_tree)
        splitter.addWidget(self.tree)
        self.reader = LessonBrowser((assets, web))
        self.reader.anchorClicked.connect(self.follow_link)
        splitter.addWidget(self.reader)
        splitter.setStretchFactor(1, 1)
        splitter.setSizes([255, 850])
        layout.addWidget(splitter, 1)
        self.setCentralWidget(root)
        first = "keys" if mode == "keys" else "home" if mode == "welcome" else self.state.get("last", "home")
        self.navigate(first)

    def t(self, key, *args):
        return self.content["ui"].get(key, key).format(*args)

    def save(self):
        self.state.update(last=self.page, level=self.level, lang=self.language)
        try:
            self.progress_file.parent.mkdir(parents=True, exist_ok=True)
            out = QSaveFile(str(self.progress_file))
            if out.open(QIODevice.OpenModeFlag.WriteOnly):
                out.write(json.dumps(self.state, ensure_ascii=False).encode("utf-8"))
                out.commit()
        except OSError:
            pass

    def change_language(self):
        self.language = self.languages.currentData()
        self.feedback.clear()
        self.navigate(self.page)

    def select_tree(self, item, _old):
        if item and (page := item.data(0, USER_ROLE)):
            self.navigate(page)

    def chapters(self, level):
        return self.content["chapters"] if level == "lapa" else self.content["levels"][level]["chapters"]

    def completed(self, level):
        return sum(bool(self.state["done"].get(ch["id"])) for ch in self.chapters(level))

    def rebuild_tree(self):
        expanded = {item.data(0, USER_ROLE) for i in range(self.tree.topLevelItemCount())
                    if (item := self.tree.topLevelItem(i)).isExpanded()}
        self.tree.blockSignals(True)
        self.tree.clear()

        def item(parent, title, page):
            node = QTreeWidgetItem(parent, [title])
            node.setData(0, USER_ROLE, page)
            node.setToolTip(0, title)
            if page == self.page:
                self.tree.setCurrentItem(node)
            return node

        item(self.tree, self.t("home"), "home")
        for level in LEVELS:
            node = item(self.tree, self.t(f"lvl_{level}"), f"level-{level}")
            for chapter in self.chapters(level):
                prefix = "✓ " if self.state["done"].get(chapter["id"]) else ""
                item(node, prefix + chapter["title"], chapter["id"])
            node.setExpanded(level == self.level or f"level-{level}" in expanded)
        item(self.tree, self.t("keysTitle"), "keys")
        item(self.tree, self.t("diplomaBtn"), "diploma")
        self.tree.blockSignals(False)

    def link(self, label, action, *args):
        index = len(self.actions)
        self.actions.append((action, args))
        return f'<a href="action:{index}">{escape(label)}</a>'

    def follow_link(self, url):
        if url.scheme() in ("https", "http", "mailto"):
            QDesktopServices.openUrl(url)
        elif url.scheme() == "action" and url.path().isdigit():
            index = int(url.path())
            if index < len(self.actions):
                action, args = self.actions[index]
                action(*args)

    def external(self, address):
        self.follow_link(QUrl(address))

    def image(self, path, width=None):
        if path.is_file():
            url = escape(QUrl.fromLocalFile(str(path.resolve())).toString())
            sizing = f' width="{width}"' if width else ""
            return f'<img src="{url}"{sizing} />'
        return ""

    def teacher(self, level, mood):
        calm = mood in ("hoodie", "timer", "lying")
        if level == "pixie":
            return self.assets / "pixie" / "pixie-lying-small.png"
        if level == "danyok":
            return self.web / "img" / ("danyok-sketch.png" if calm else "danyok.png")
        return self.assets / "lapa" / f"lapa-{mood}-small.png"

    def hero(self, title, intro, level="lapa", mood="wave"):
        return (f'<table width="100%" cellspacing="0"><tr><td><h1>{title}</h1>'
                f'<p>{intro}</p></td><td width="145" align="right">'
                f'{self.image(self.teacher(level, mood), 130)}</td></tr></table>')

    def navigate(self, page, preserve_scroll=False):
        self.content = self.course.load(self.language)
        self.actions = []
        self.chapter = None
        level = page.removeprefix("level-") if isinstance(page, str) else ""
        if page == "keys":
            body = self.keys_page()
        elif page == "diploma":
            body = self.diploma_page()
        elif level in LEVELS and page.startswith("level-"):
            self.level = level
            body = self.level_page()
        else:
            for candidate in LEVELS:
                if chapter := next((ch for ch in self.chapters(candidate) if ch["id"] == page), None):
                    self.level, self.chapter = candidate, chapter
                    break
            if self.chapter:
                body = self.chapter_page()
            else:
                page, body = "home", self.home_page()
        self.page = page
        self.setWindowTitle(f'{self.t("school")} · FurrOS')
        self.brand.setText(self.t("school"))
        self.tree.setAccessibleName(self.t("chaptersTitle"))
        self.languages.setAccessibleName(self.t("language"))
        self.progress.setText(self.t("progress", self.completed(self.level), len(self.chapters(self.level))))
        scroll = self.reader.verticalScrollBar().value() if preserve_scroll else 0
        self.reader.setHtml(body)
        self.reader.verticalScrollBar().setValue(scroll)
        self.rebuild_tree()
        self.save()

    def next_link(self, levels):
        for level in levels:
            if chapter := next((ch for ch in self.chapters(level) if not self.state["done"].get(ch["id"])), None):
                return self.link(self.t("continue" if self.state["done"] else "start") + " →",
                                 self.navigate, chapter["id"])
        return self.link(self.t("diplomaBtn"), self.navigate, "diploma")

    def home_page(self):
        body = [self.hero(self.t("homeTitle"), self.t("homeIntro")),
                self.next_link((self.level, *[level for level in LEVELS if level != self.level])),
                f'<h2>{self.t("quickTitle")}</h2>']
        for key, target in QUICK_ACTIONS.items():
            action = self.external if target.startswith("https://") else self.open_terminal
            body.append(f'<p><b>{self.link(self.t("q_" + key), action, target)}</b><br>'
                        f'{self.t("q_" + key + "_d")}</p>')
        body.append(f'<h2>{self.t("levelsTitle")}</h2><p>{self.t("levelsIntro")}</p>')
        for level in LEVELS:
            body.append(f'<p>{self.link(self.t("lvl_" + level), self.navigate, "level-" + level)}'
                        f' · {self.t("lvlIntro_" + level)}</p>')
        body.append(f'<p>{self.link(self.t("reset"), self.reset)}</p>')
        return "".join(body)

    def level_page(self):
        level = self.level
        chapters = self.chapters(level)
        body = [self.hero(self.t("lvlHello_" + level), self.t("lvlText_" + level), level)]
        level_index = LEVELS.index(level)
        if level_index:
            previous = LEVELS[level_index - 1]
            if self.completed(previous) < len(self.chapters(previous)):
                body.append(f'<p>💡 {self.t("lvlFirst", self.t("lvl_" + previous))}</p>')
        body.extend((self.next_link((level,)), f'<h2>{self.t("badges")}</h2>'))
        badges = []
        for chapter in chapters:
            color = "#78e6a0" if self.state["done"].get(chapter["id"]) else "#c8aab4"
            badges.append(f'<span style="color:{color}">{chapter["badge"]}</span>')
        body.extend((" · ".join(badges), f'<h2>{self.t("chaptersTitle")}</h2>'))
        for chapter in chapters:
            done = "✓ " if self.state["done"].get(chapter["id"]) else ""
            body.append(f'<p><b>{self.link(done + chapter["title"], self.navigate, chapter["id"])}</b>'
                        f'<br>{chapter["intro"]}</p>')
        return "".join(body)

    @staticmethod
    def table(headers, rows):
        heading = "".join(f"<th>{cell}</th>" for cell in headers)
        cells = "".join("<tr>" + "".join(f"<td>{cell}</td>" for cell in row) + "</tr>" for row in rows)
        return f'<table width="100%" cellspacing="3" cellpadding="6"><tr>{heading}</tr>{cells}</table>'

    def keys_table(self, desktop):
        keys = self.course.keys.get(desktop, self.course.keys["kde"])["keys"]
        descriptions = self.content["keydesc"]
        return self.table([self.t("keyCombo"), self.t("keyAction")],
                          [(escape(combo), escape(descriptions.get(key, key))) for combo, key in keys])

    def keys_page(self):
        current = self.course.keys.get(self.desktop)
        blocks = [self.hero(self.t("keysTitle"), self.t("keysIntro"), mood="timer")]
        if current:
            blocks.append(f'<h2>{self.t("yourDesktop")} · {current["name"]}</h2>{self.keys_table(self.desktop)}')
        blocks.append(f'<h2>{self.t("everywhere")}</h2>{self.keys_table("common")}')
        blocks.append(f'<h2>{self.t("otherDesktops")}</h2>')
        blocks.append(" · ".join(self.link(value["name"], self.change_keys, key)
                                  for key, value in self.course.keys.items() if key != "common"))
        blocks.append(self.keys_table(self.key_desktop))
        return "".join(blocks)

    def change_keys(self, desktop):
        self.key_desktop = desktop
        self.navigate("keys", preserve_scroll=True)

    def block(self, block):
        for key, tag in (("p", "p"), ("h", "h3"), ("warn", "blockquote"), ("tip", "blockquote")):
            if key in block:
                return f"<{tag}>{('💡 ' if key == 'tip' else '⚠ ' if key == 'warn' else '')}{block[key]}</{tag}>"
        for tag in ("ul", "ol"):
            if tag in block:
                return f"<{tag}>" + "".join(f"<li>{line}</li>" for line in block[tag]) + f"</{tag}>"
        if message := block.get("lapa") or block.get("say"):
            level = "lapa" if block.get("lapa") else self.level
            who = self.t("lapaSays" if level == "lapa" else "says_" + level)
            portrait = self.image(self.teacher(level, block.get("mood", "hoodie")), 56)
            return f'<table width="100%"><tr><td width="66">{portrait}</td><td><b>{who}</b><br>{message}</td></tr></table>'
        if command := block.get("cmd"):
            copy = self.link(self.t("copy"), self.copy, command)
            terminal = "" if block.get("noRun") else f' · {self.link(self.t("tryTerm"), self.open_terminal, command)}'
            return f'<pre>{escape(command)}</pre><p>{copy}{terminal}</p><p class="dim">{block.get("note", "")}</p>'
        if table := block.get("table"):
            return self.table(table["head"], table["rows"])
        if block.get("keys"):
            return self.keys_table(self.desktop)
        if exercise := block.get("terminal"):
            return f'<p>{self.link(self.content["term"]["title"], self.practice, exercise)}</p>'
        if image := block.get("img"):
            return f'<p>{self.image(self.assets / image, 560)}<br>{block.get("cap", "")}</p>'
        return ""

    def chapter_page(self):
        chapter = self.chapter
        chapters = self.chapters(self.level)
        index = chapters.index(chapter)
        body = [self.hero(chapter["title"], chapter["intro"], self.level, chapter.get("mood", "wave"))]
        for lesson in chapter["lessons"]:
            body.append(f'<h2>{lesson["title"]}</h2>')
            body.extend(self.block(block) for block in lesson["blocks"])
        if chapter.get("quiz"):
            body.extend((f'<h2>{self.t("quiz")}</h2>', f'<p>{self.t("quizIntro")}</p>'))
            answered = self.state["quiz"].get(chapter["id"], {})
            for number, question in enumerate(chapter["quiz"]):
                body.append(f'<p><b>{number + 1}. {question["q"]}</b></p>')
                order = list(range(len(question["a"])))
                random.Random(f'{chapter["id"]}:{number}').shuffle(order)
                solved = isinstance(answered, dict) and answered.get(str(number)) is True
                for choice in order:
                    label = question["a"][choice]
                    if solved and choice == question["ok"]:
                        label = "✓ " + label
                    body.append(f'<p>{self.link(label, self.answer, number, choice)}</p>')
                if solved:
                    body.append(f'<p style="color:#78e6a0">✓ {question.get("why", "")}</p>')
                if self.feedback.get((chapter["id"], number)) == "wrong":
                    body.append(f'<p style="color:#ff8088">✕ {self.t("wrong")}</p>')
        prev = chapters[index - 1]["id"] if index else f"level-{self.level}"
        after = chapters[index + 1]["id"] if index + 1 < len(chapters) else "diploma"
        body.append(f'<p>{self.link("← " + self.t("prev"), self.navigate, prev)} · '
                    f'{self.link(self.t("next") + " →", self.advance, after)}</p>')
        return "".join(body)

    def advance(self, after):
        if not self.chapter.get("quiz"):
            self.mark_done()
        self.navigate(after)

    def mark_done(self):
        key = self.chapter["id"]
        if not self.state["done"].get(key):
            self.state["done"][key] = True
            self.statusBar().showMessage(self.t("chapterDone", self.chapter["badge"]), 4000)

    def answer(self, question, choice):
        chapter = self.chapter
        key = chapter["id"]
        if choice == chapter["quiz"][question]["ok"]:
            answered = self.state["quiz"].get(key)
            if not isinstance(answered, dict):
                answered = self.state["quiz"][key] = {}
            answered[str(question)] = True
            self.feedback.pop((key, question), None)
            if all(answered.get(str(i)) is True for i in range(len(chapter["quiz"]))):
                self.mark_done()
        else:
            self.feedback[key, question] = "wrong"
        self.navigate(key, preserve_scroll=True)

    def diploma_page(self):
        remaining = len(self.chapters(self.level)) - self.completed(self.level)
        suffix = "" if self.level == "lapa" else "_" + self.level
        body = [self.link("← " + self.t("lvl_" + self.level), self.navigate, "level-" + self.level)]
        if remaining:
            body.insert(0, self.hero(self.t("notYetTitle"), self.t("notYetText", remaining), self.level))
            return "".join(body)
        badges = "".join(f'<li>{ch["badge"]}</li>' for ch in self.chapters(self.level))
        body.insert(0, self.hero(self.t("diplomaTitle" + suffix), self.t("diplomaText" + suffix), self.level))
        body.insert(1, f"<ul>{badges}</ul>")
        next_index = LEVELS.index(self.level) + 1
        if next_index < len(LEVELS):
            level = LEVELS[next_index]
            body.append(" · " + self.link(self.t("nextLevel", self.t("lvl_" + level)), self.navigate, "level-" + level))
        return "".join(body)

    def reset(self):
        now = monotonic()
        if not self.reset_at or now - self.reset_at >= 3:
            self.reset_at = now
            self.statusBar().showMessage(self.t("resetConfirm"), 3000)
            return
        self.reset_at = 0.0
        self.state = {"done": {}, "quiz": {}, "resetAt": time_ns() // 1_000_000}
        self.level = "lapa"
        self.feedback.clear()
        self.navigate("home")

    def copy(self, text):
        QApplication.clipboard().setText(text)
        self.statusBar().showMessage(self.t("copied"), 2000)

    def open_terminal(self, command):
        try:
            opened = self.terminal(command)
        except OSError:
            opened = False
        if opened:
            self.statusBar().showMessage(self.t("opened"), 2000)
        else:
            self.copy(command)

    def practice(self, exercise):
        dialog = PracticeTerminal(self, self.course, self.language, exercise)
        dialog.exec()
        dialog.deleteLater()
