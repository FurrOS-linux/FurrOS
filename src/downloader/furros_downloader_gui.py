#!/usr/bin/env python3
"""FurrOS Downloader — the window. Lapa, Pixie and Danyok walk the person through downloading the FurrOS ISO:
a short intro scene, the download with a paw-print progress bar and Pixie's tips, Danyok gluing the parts together,
the check, and a little celebration. It can write a verified ISO to USB on Linux and Windows.

    python3 furros_downloader_gui.py              the latest public build
    python3 furros_downloader_gui.py --demo       the whole show without downloading anything (for screenshots)
    python3 furros_downloader_gui.py --repo owner/name --tag test-xxxx   (GITHUB_TOKEN for a private repository)
"""
import argparse
import errno
import math
import os
import random
import sys
import time
from pathlib import Path

from PySide6.QtCore import (QEvent, QEasingCurve, QPoint, QPointF, QPropertyAnimation, QRectF, QSettings, Qt, QThread, QTimer,
                            QUrl, QVariantAnimation, Signal)
from PySide6.QtGui import (QColor, QConicalGradient, QDesktopServices, QFont, QFontDatabase, QIcon, QLinearGradient, QPainter,
                           QPainterPath, QPalette, QPen, QPixmap, QTransform)
from PySide6.QtWidgets import (QApplication, QBoxLayout, QCheckBox, QComboBox, QFileDialog, QGraphicsDropShadowEffect,
                               QGraphicsOpacityEffect, QHBoxLayout, QLabel, QLineEdit, QMessageBox, QPushButton, QStackedLayout,
                               QListView, QSpacerItem, QStyledItemDelegate, QVBoxLayout, QWidget)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import furros_dl_core as core  # noqa: E402
import furros_dl_i18n as I18N  # noqa: E402

ASSETS = Path(__file__).resolve().parent / "assets"
C = dict(bg="#1E1218", bg2="#2A1A22", surface="#2A1A22", surface2="#3A2430", text="#FFECEC", dim="#C8AAB4",
         cyan="#7FF0F0", pink="#FF8CBE", red="#E23A44", maroon="#781C2C", ok="#78E6A0", warn="#FFBE5A",
         ink="#0E080B", cream="#FFF6F0", lemon="#FFD84A")
# the name tag colour of each character's speech bubble
VOICE = {"lapa": C["pink"], "pixie": C["cyan"], "danyok": C["lemon"]}
LANG = "ru"
RU = True
LINUX = sys.platform.startswith("linux")
WINDOWS = sys.platform == "win32"


def downloader_build(combined):
    name = "VERSION.combined" if combined else "VERSION"
    try:
        version = Path(__file__).with_name(name).read_text(encoding="ascii").strip()
    except OSError:
        return "unknown"
    return version


def T(ru, en):
    """Russian and English sit next to each other in the code; Polish, Spanish and German come from furros_dl_i18n."""
    if LANG == "ru":
        return ru
    if LANG == "en":
        return en
    if LANG == "de":
        return I18N.TR_DE.get(en, en)
    return I18N.TR.get(en, (en, en))[0 if LANG == "pl" else 1]


def F(key, *args):
    return I18N.FMT[key][LANG].format(*args)


def pix(name):
    return QPixmap(str(ASSETS / name))


QSS = f"""
* {{ font-family: Nunito; color: {C['text']}; }}
QDialog, QFileDialog, QMenu, QAbstractItemView, QPlainTextEdit, QTextEdit {{
    background-color: {C['surface']}; color: {C['text']};
    selection-background-color: {C['cyan']}; selection-color: {C['ink']};
}}
QMenu {{ padding: 5px; border: 2px solid {C['ink']}; }}
QMenu::item {{ padding: 6px 22px; border-radius: 6px; }}
QMenu::item:selected, QAbstractItemView::item:selected {{ background: {C['cyan']}; color: {C['ink']}; }}
QMenu::item:disabled {{ color: {C['dim']}; }}
QMenu::separator {{ height: 1px; background: #684859; margin: 4px; }}
QHeaderView::section, QFileDialog QToolButton {{ background: {C['surface2']}; color: {C['text']}; padding: 5px; }}
QComboBox {{ background: {C['surface2']}; color: {C['text']}; font-size: 15px; font-weight: 700;
             border: 2px solid {C['ink']}; border-radius: 11px; padding: 7px 12px; }}
QComboBox:hover, QComboBox:focus, QComboBox:on {{ border-color: {C['pink']}; background: #4A2E3C; }}
QComboBox:disabled {{ color: {C['dim']}; background: {C['surface']}; }}
QComboBox#channel::drop-down {{ width: 34px; border: none; }}
QComboBox#channel::down-arrow {{ image: none; }}
QListView#channelOptions {{ border: 2px solid {C['pink']}; background: {C['surface']};
    padding: 4px; outline: 0; font-size: 15px; font-weight: 700; }}
QListView#channelOptions::item {{ padding: 8px 10px; border-radius: 7px; color: {C['text']}; }}
QListView#channelOptions::item:hover {{ background: #593447; color: white; }}
QListView#channelOptions::item:selected {{ background: {C['cyan']}; color: {C['ink']}; }}
QFileDialog QPushButton {{ padding: 5px 12px; }}
QToolTip {{ background-color: #26161E; color: #FFF4F7; border: 1px solid #FF96C6;
            padding: 5px 8px; font-size: 15px; opacity: 255; }}
QMessageBox, QMessageBox QDialogButtonBox {{ background-color: {C['surface']}; }}
QMessageBox QLabel {{ color: {C['text']}; background-color: transparent; font-size: 15px; }}
QLabel#title {{ font-size: 36px; font-weight: 900; }}
QLabel#big {{ font-size: 50px; font-weight: 900; color: {C['cyan']}; }}
QLabel#dim {{ color: {C['dim']}; font-size: 14px; }}
QLabel#stage {{ font-size: 20px; font-weight: 800; }}
QLabel#chip {{ background: {C['maroon']}; border: 2px solid {C['ink']}; border-radius: 10px; padding: 2px 10px;
               font-size: 12px; font-weight: 900; }}
QWidget#card {{ background: {C['surface']}; border: 3px solid {C['ink']}; border-radius: 18px; }}
QPushButton {{ background: {C['surface2']}; border: 3px solid {C['ink']}; border-radius: 14px; padding: 9px 22px;
               font-size: 15px; font-weight: 800; }}
QPushButton:hover {{ background: #4A2E3C; }}
QPushButton:focus {{ border-color: {C['pink']}; }}
QPushButton:checked {{ background: {C['maroon']}; border-color: {C['pink']}; }}
QPushButton:disabled {{ color: #7A6068; }}
QPushButton#go {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:0, stop:0 {C['pink']}, stop:1 {C['cyan']});
                  color: {C['ink']}; font-size: 20px; font-weight: 900; padding: 13px 44px; border-radius: 20px; }}
QPushButton#go:hover {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:0, stop:0 #FFA4CC, stop:1 #A4FFFF); }}
QPushButton#go:disabled {{ background: #3E5A5C; color: #1E2A2B; }}
QPushButton#skip {{ background: rgba(14,8,11,0.55); border: 2px solid {C['ink']}; font-size: 13px; padding: 6px 16px; }}
QLineEdit {{ background: {C['bg']}; border: 3px solid {C['ink']}; border-radius: 12px; padding: 8px 12px;
             font-size: 14px; }}
QLineEdit:focus {{ border-color: {C['pink']}; }}
QCheckBox {{ font-size: 14px; spacing: 10px; }}
QCheckBox::indicator {{ width: 20px; height: 20px; border-radius: 7px; border: 3px solid {C['ink']};
                        background: {C['surface2']}; }}
QCheckBox::indicator:checked {{ background: {C['cyan']}; }}
QCheckBox::indicator:disabled {{ border-color: #6E5560; }}
"""

def apply_theme(app):
    if app.property("furrosTheme"):
        return
    QApplication.setAttribute(Qt.ApplicationAttribute.AA_DontUseNativeDialogs, True)
    app.setStyle("Fusion")
    palette = QPalette()
    for role, name in {
        "Window": "surface", "WindowText": "text", "Base": "bg", "AlternateBase": "surface",
        "Button": "surface2", "ButtonText": "text", "Text": "text", "PlaceholderText": "dim",
        "Highlight": "cyan", "HighlightedText": "ink", "Link": "pink", "LinkVisited": "cyan",
        "ToolTipBase": "surface", "ToolTipText": "text",
    }.items():
        palette.setColor(getattr(QPalette.ColorRole, role), QColor(C[name]))
    app.setPalette(palette)
    app.setStyleSheet(QSS)
    app.setProperty("furrosTheme", True)


class ChannelPicker(QComboBox):
    def __init__(self):
        super().__init__()
        self.setObjectName("channel")
        options = QListView()
        options.setObjectName("channelOptions")
        self.setView(options)
        self.setItemDelegate(QStyledItemDelegate(options))

    def paintEvent(self, event):
        super().paintEvent(event)
        painter = QPainter(self)
        painter.setRenderHint(QPainter.Antialiasing)
        painter.setPen(QPen(QColor(C["cyan" if self.isEnabled() else "dim"]), 2.5,
                            Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
        painter.translate(self.width() - 19, self.height() / 2)
        if self.view().isVisible():
            painter.rotate(180)
        painter.drawPolyline([QPointF(-5, -2), QPointF(0, 3), QPointF(5, -2)])
        painter.end()


TIPS = [
    ("16 рабочих столов или консоль без графики. Доступные варианты зависят от образа.",
     "Choose from 16 desktops or a text console. The options depend on the image."),
    ("Школа Лапы научит основам Linux прямо после установки. Без скучных лекций, обещаю.",
     "Lapa's School teaches Linux basics right after install. No boring lectures, promise."),
    ("Если в меню загрузки есть снимки Btrfs, можно временно загрузить прежнюю систему. Файлы в домашней папке не откатятся.",
     "If your boot menu offers Btrfs snapshots, you can start an earlier system temporarily. Your home files stay as they are."),
    ("Живые обои двигаются прямо на рабочем столе. Мои любимые — с Лапой.",
     "Live wallpapers move right on your desktop. My favourites are the Lapa ones."),
    ("FurrOS встаёт рядом с Windows: при включении выбираешь систему.",
     "FurrOS installs next to Windows: you choose the system when the computer starts."),
    ("Перед установкой сделай резервную копию важных файлов. Для Lite подготовь интернет.",
     "Back up your important files before installing. Have an internet connection ready for Lite."),
    ("В установщике пять языков. Для системы можно отдельно выбрать язык и раскладку клавиатуры.",
     "The installer speaks five languages. You can choose your system language and keyboard layout separately."),
    ("Меню загрузки зависит от прошивки. На старых ПК вместо FurrBoot может открыться GRUB.",
     "The boot menu depends on your firmware. On older PCs you may see GRUB instead of FurrBoot."),
    ("Когда вставлять флешку? Можно после загрузки ISO. При записи всё на выбранной флешке будет удалено.",
     "When should I plug in the USB stick? After downloading the ISO is fine. Writing erases the selected stick."),
    ("Как загрузиться с флешки? Перезагрузи компьютер и открой меню загрузки. Часто это F11, F12 или Esc.",
     "How do I boot from USB? Reboot and open the boot menu, usually with F11, F12 or Esc."),
    ("Если интернет оборвётся — ничего страшного, загрузка продолжится с того же места.",
     "If the internet drops — no worries, the download resumes from the same point."),
]


# ------------------------------------------------------------------ animated pieces

class AnimatedWidget(QWidget):
    """Run continuous motion only while Qt shows the widget."""

    motion: QTimer | QVariantAnimation

    def showEvent(self, event):
        super().showEvent(event)
        self.motion.start()

    def hideEvent(self, event):
        self.motion.stop()
        super().hideEvent(event)


class Backdrop(AnimatedWidget):
    """Maroon stripes drifting slowly and paw prints floating up — the FurrOS look, alive."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setAttribute(Qt.WA_TransparentForMouseEvents)
        self.paw = pix("paw.png")
        self.t = 0.0
        self.parts = [self._particle(initial=True) for _ in range(26)]
        self.motion = QTimer(self, interval=33, timeout=self._tick)

    def _particle(self, initial=False):
        return dict(x=random.random(), y=random.random() if initial else 1 + 30 / max(self.height(), 1), s=random.uniform(14, 34),
                    v=random.uniform(0.25, 0.9), r=random.uniform(0, 360), vr=random.uniform(-0.6, 0.6),
                    a=random.uniform(0.05, 0.16), heart=random.random() < 0.3)

    def resizeEvent(self, event):
        area = event.size().width() * event.size().height()
        count = min(80, max(26, round(26 * area / (960 * 640))))
        del self.parts[count:]
        self.parts.extend(self._particle(initial=True) for _ in range(count - len(self.parts)))
        super().resizeEvent(event)

    def _tick(self):
        self.t += 0.033
        width, height = max(self.width(), 1), max(self.height(), 1)
        for i, p in enumerate(self.parts):
            p["y"] -= p["v"] / height
            p["x"] += math.sin(self.t + i) * 0.25 / width
            p["r"] += p["vr"]
            if p["y"] < -40 / height:
                self.parts[i] = self._particle()
        self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        g = QLinearGradient(0, 0, 0, self.height())
        g.setColorAt(0, QColor("#2B1620"))
        g.setColorAt(1, QColor(C["bg"]))
        p.fillRect(self.rect(), g)
        # diagonal stripes, drifting
        p.save()
        p.setPen(Qt.NoPen)
        p.setBrush(QColor(120, 28, 44, 34))
        off = (self.t * 12) % 120
        p.translate(-off, 0)
        p.shear(-0.6, 0)
        for x in range(-200, self.width() + 800, 120):
            p.drawRect(QRectF(x, 0, 52, self.height()))
        p.restore()
        for q in self.parts:
            p.save()
            p.setOpacity(q["a"])
            p.translate(q["x"] * self.width(), q["y"] * self.height())
            p.rotate(q["r"])
            s = q["s"]
            if q["heart"]:
                path = QPainterPath()
                path.moveTo(0, s * 0.3)
                path.cubicTo(-s * 0.6, -s * 0.2, -s * 0.2, -s * 0.6, 0, -s * 0.2)
                path.cubicTo(s * 0.2, -s * 0.6, s * 0.6, -s * 0.2, 0, s * 0.3)
                p.fillPath(path, QColor(C["pink"]))
            else:
                p.drawPixmap(QRectF(-s / 2, -s / 2, s, s), self.paw, QRectF(self.paw.rect()))
            p.restore()


class Actor(AnimatedWidget):
    """A character: slides in with a bounce, breathes (idle bob), hops, shakes, swaps poses."""

    def __init__(self, image, height, parent=None, flip=False, head=0.5):
        super().__init__(parent)
        self.head_x = 1 - head if flip else head  # where the head is, as a share of the picture's width
        self.setAttribute(Qt.WA_TransparentForMouseEvents)
        self.h = height
        self.flip = flip
        self._bob = 0.0
        self._hop = 0.0
        self._shake = 0.0
        self.home = QPoint(0, 0)
        self.set_image(image)
        self.idle = QVariantAnimation(self, startValue=0.0, endValue=2 * math.pi, duration=2600, loopCount=-1)
        self.idle.valueChanged.connect(lambda v: self._set("_bob", math.sin(v) * 5))
        self.motion = self.idle

    def set_image(self, image):
        pm = pix(image) if isinstance(image, str) else image
        pm = pm.scaledToHeight(self.h, Qt.SmoothTransformation)
        if self.flip:
            pm = pm.transformed(QTransform().scale(-1, 1))
        self.pm = pm
        self.setFixedSize(pm.width(), pm.height() + 30)
        self.update()

    def _set(self, name, v):
        setattr(self, name, v)
        self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.SmoothPixmapTransform)
        # soft shadow under the feet, smaller while in the air
        lift = self._hop + max(self._bob, 0)
        p.setPen(Qt.NoPen)
        p.setBrush(QColor(0, 0, 0, 60))
        sw = self.width() * (0.55 - lift / 200)
        p.drawEllipse(QRectF((self.width() - sw) / 2, self.height() - 22, sw, 14))
        p.drawPixmap(int(self._shake), int(18 - self._hop - self._bob), self.pm)

    def hop(self, height=34, ms=420):
        a = QVariantAnimation(self, startValue=0.0, endValue=math.pi, duration=ms)
        a.valueChanged.connect(lambda v: self._set("_hop", math.sin(v) * height))
        a.start(QPropertyAnimation.DeleteWhenStopped)

    def shake(self):
        a = QVariantAnimation(self, startValue=0.0, endValue=6 * math.pi, duration=520)
        a.valueChanged.connect(lambda v: self._set("_shake", math.sin(v) * 9 * (1 - v / (6 * math.pi))))
        a.start(QPropertyAnimation.DeleteWhenStopped)

    def place(self, pos):
        self.home = QPoint(pos)
        self.move(pos)

    def head(self):
        """Top middle of the picture at its resting spot: where a speech bubble's tail points."""
        return QPoint(self.home.x() + int(self.width() * self.head_x), self.home.y() + 18)

    def slide_in(self, start, end, ms=700, delay=0):
        self.home = QPoint(end)
        self.move(start)
        self.show()
        a = QPropertyAnimation(self, b"pos", self, duration=ms, startValue=start, endValue=end,
                               easingCurve=QEasingCurve.OutBack)
        if delay:
            QTimer.singleShot(delay, a, lambda: a.start(QPropertyAnimation.DeleteWhenStopped))
        else:
            a.start(QPropertyAnimation.DeleteWhenStopped)


class Bubble(QWidget):
    """Speech bubble of the FurrOS look (cream box, ink outline, hard shadow, the speaker's name on a coloured tag).
    say(actor, ...) puts it right above that character, the tail pointing straight down at the head, so it's
    always clear who talks. The text types itself out."""

    TAIL, SHADOW, GAP = 22, 5, 4

    def __init__(self, parent=None, *, width=380):
        super().__init__(parent)
        self.tail_x = width / 2
        self.preferred_width = width
        self.setFixedWidth(width)
        self.lbl = QLabel(self)
        self.lbl.setWordWrap(True)
        self.lbl.setStyleSheet(f"font-size: 17px; font-weight: 700; color: {C['bg']};")
        self.name = QLabel(self)
        self.color = C["pink"]
        self.full = ""
        self.typer = QTimer(self, interval=16, timeout=self._type)
        self.op = QGraphicsOpacityEffect(self)
        self.setGraphicsEffect(self.op)

    def say(self, actor, who, text, voice="lapa"):
        self.hide()
        self.setFixedWidth(min(self.preferred_width, max(180, self.parentWidget().width() - 24)))
        self.color = VOICE.get(voice, C["pink"])
        self.name.setText(who.upper())
        self.name.setStyleSheet(f"font-size: 12px; font-weight: 900; color: {C['ink']}; background: {self.color};"
                                f"border: 2px solid {C['ink']}; border-radius: 9px; padding: 1px 10px;")
        self.name.adjustSize()
        self.full, self.n = text, 0
        self.lbl.setText("")
        self.lbl.setFixedWidth(self.width() - 52 - self.SHADOW)
        self.lbl.setText(text)
        self.lbl.adjustSize()
        h = self.lbl.height() + 58 + self.TAIL + self.SHADOW
        self.setFixedHeight(h)
        self.name.move(20, 0)
        self.lbl.move(24, 30)
        self.lbl.setText("")
        self.aim(actor)
        self.typer.start()
        fade = QPropertyAnimation(self.op, b"opacity", self, duration=250, startValue=0.0, endValue=1.0)
        fade.start(QPropertyAnimation.DeleteWhenStopped)
        self.show()

    def aim(self, actor):
        """Stand right above the actor: centred on it when there's room, the tail always on its head."""
        head = actor.head()
        pw = self.parentWidget().width()
        x = min(max(head.x() - self.width() // 2, 14), pw - self.width() - 14)
        self.tail_x = min(max(head.x() - x, 34), self.width() - 34 - self.SHADOW)
        self.move(x, head.y() - self.height() + self.GAP)
        self.update()

    def typing(self):
        return self.typer.isActive()

    def _type(self):
        self.n += 2
        self.lbl.setText(self.full[:self.n])
        if self.n >= len(self.full):
            self.typer.stop()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        sh, tl = self.SHADOW, self.TAIL
        r = QRectF(3, 11, self.width() - 6 - sh, self.height() - 14 - sh - tl)
        path = QPainterPath()
        path.addRoundedRect(r, 18, 18)
        tail = QPainterPath()
        x = self.tail_x
        tail.moveTo(x - 15, r.bottom() - 4)
        tail.lineTo(x, r.bottom() + tl)
        tail.lineTo(x + 15, r.bottom() - 4)
        tail.closeSubpath()
        path = path.united(tail)
        p.fillPath(path.translated(sh, sh), QColor(C["ink"]))       # the hard shadow of the FurrOS cards
        p.setPen(QPen(QColor(C["ink"]), 3))
        p.setBrush(QColor(C["cream"]))
        p.drawPath(path)
        p.setPen(Qt.NoPen)                                          # a strip of the speaker's colour on the left
        p.setBrush(QColor(self.color))
        p.drawRoundedRect(QRectF(r.left() + 6, r.top() + 22, 5, max(r.height() - 34, 8)), 2, 2)


class PawBar(AnimatedWidget):
    """Progress: a glowing pink-to-cyan track, paw prints stamped along the filled part, a paw that runs at the head.
    busy(): a shimmer for steps without a percentage."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedHeight(64)
        self.value = 0.0
        self.shown = 0.0
        self.t = 0.0
        self.busy_mode = False
        self.paw = pix("paw.png")
        self.motion = QTimer(self, interval=16, timeout=self._tick)

    def set_value(self, v):
        self.value = max(0.0, min(1.0, v))
        self.busy_mode = False

    def busy(self):
        self.busy_mode = True

    def _tick(self):
        self.t += 0.016
        self.shown += (self.value - self.shown) * 0.12
        self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        track = QRectF(19, 34, max(1, self.width() - 38), 22)
        p.setPen(Qt.NoPen)
        p.setBrush(QColor(0, 0, 0, 90))
        p.drawRoundedRect(track, 11, 11)
        if self.busy_mode:
            p.save()
            clip = QPainterPath()
            clip.addRoundedRect(track, 11, 11)
            p.setClipPath(clip)
            w = track.width() * 0.3
            x = track.left() + ((self.t * 0.6) % 1.3 - 0.3) * track.width()
            g = QLinearGradient(x, 0, x + w, 0)
            g.setColorAt(0, QColor(255, 140, 190, 0))
            g.setColorAt(0.5, QColor(C["cyan"]))
            g.setColorAt(1, QColor(127, 240, 240, 0))
            p.setBrush(g)
            p.drawRoundedRect(QRectF(x, track.top(), w, track.height()), 11, 11)
            p.restore()
            return
        fw = track.width() * self.shown
        if fw > 1:
            fill = QRectF(track.left(), track.top(), max(fw, 22), track.height())
            g = QLinearGradient(track.left(), 0, track.right(), 0)
            g.setColorAt(0, QColor(C["pink"]))
            g.setColorAt(1, QColor(C["cyan"]))
            p.setBrush(g)
            p.drawRoundedRect(fill, 11, 11)
            # moving shine
            p.save()
            clip = QPainterPath()
            clip.addRoundedRect(fill, 11, 11)
            p.setClipPath(clip)
            sx = fill.left() + (self.t * 160) % (fill.width() + 120) - 60
            sg = QLinearGradient(sx, 0, sx + 60, 0)
            sg.setColorAt(0, QColor(255, 255, 255, 0))
            sg.setColorAt(0.5, QColor(255, 255, 255, 110))
            sg.setColorAt(1, QColor(255, 255, 255, 0))
            p.setBrush(sg)
            p.drawRect(QRectF(sx, fill.top(), 60, fill.height()))
            p.restore()
            # paw prints stamped along the way
            p.setOpacity(0.55)
            step = 46
            for i, x in enumerate(range(int(track.left()) + 14, int(track.left() + fw) - 30, step)):
                y = track.top() + (3 if i % 2 else 9)
                p.drawPixmap(QRectF(x, y, 12, 12), self.paw, QRectF(self.paw.rect()))
            p.setOpacity(1.0)
        # the runner at the head of the bar
        hx = track.left() + fw
        hop = abs(math.sin(self.t * 9)) * 10 if 0 < self.value < 1 else 0
        p.drawPixmap(QRectF(hx - 18, track.top() - 22 - hop, 36, 36), self.paw, QRectF(self.paw.rect()))


class DiscMerge(AnimatedWidget):
    """The FurrOS disc, cut in half: the halves of one finished disc (logo in the middle) slide together while the
    parts are joined, sparks fly along the seam, and once whole the disc glows and a light sweeps over it."""

    R = 72

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedSize(300, 200)
        self.v = 0.0
        self.t = 0.0
        self.sparks = []
        self.disc = self._render()
        self.motion = QTimer(self, interval=16, timeout=self._tick)

    def _render(self):
        r = self.R
        size = 2 * r + 4
        pm = QPixmap(size, size)
        pm.fill(Qt.transparent)
        p = QPainter(pm)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)
        c = QPointF(size / 2, size / 2)
        # the shiny data side: a rainbow sheen like a real disc, in FurrOS colours
        sheen = QConicalGradient(c, 35)
        for at, col in ((0.0, "#DDE6F0"), (0.12, C["cyan"]), (0.25, "#F4F7FB"), (0.38, C["pink"]),
                        (0.5, "#DDE6F0"), (0.62, C["cyan"]), (0.75, "#F4F7FB"), (0.88, C["pink"]), (1.0, "#DDE6F0")):
            sheen.setColorAt(at, QColor(col))
        p.setPen(QPen(QColor("#FFF6F8"), 2.5))
        p.setBrush(sheen)
        p.drawEllipse(c, r, r)
        # faint grooves
        p.setBrush(Qt.NoBrush)
        for k in range(6):
            p.setPen(QPen(QColor(255, 255, 255, 45), 1))
            p.drawEllipse(c, r * (0.55 + k * 0.07), r * (0.55 + k * 0.07))
        # the label with the paw logo
        p.setPen(QPen(QColor(C["pink"]), 3))
        p.setBrush(QColor(C["maroon"]))
        p.drawEllipse(c, r * 0.48, r * 0.48)
        paw = pix("paw.png")
        s = r * 0.62
        p.drawPixmap(QRectF(c.x() - s / 2, c.y() - s / 2 - 2, s, s), paw, QRectF(paw.rect()))
        p.end()
        return pm

    def set_value(self, v):
        if v > self.v and v < 1:
            for _ in range(3):
                self.sparks.append(dict(x=0.0, y=random.uniform(-self.R, self.R), vx=random.uniform(-2.5, 2.5),
                                        vy=random.uniform(-2, 2), life=1.0, c=random.choice([C["cyan"], C["pink"], "#FFFFFF"])))
        self.v = v

    def _tick(self):
        self.t += 0.016
        for s in self.sparks:
            s["x"] += s["vx"]
            s["y"] += s["vy"]
            s["life"] -= 0.04
        self.sparks = [s for s in self.sparks if s["life"] > 0]
        self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)
        cx, cy = self.width() / 2, self.height() / 2
        d = self.disc
        half = d.width() / 2
        gap = (1 - min(self.v, 1)) * 58
        wob = math.sin(self.t * 5) * 2.5 * (1 - self.v)
        whole = self.v >= 0.999
        if whole:
            glow_a = 0.5 + 0.5 * math.sin(self.t * 5)
            for k in range(3):
                p.setPen(QPen(QColor(127, 240, 240, int(70 * glow_a / (k + 1))), 8 - k * 2))
                p.setBrush(Qt.NoBrush)
                p.drawEllipse(QPointF(cx, cy), self.R + 6 + k * 5, self.R + 6 + k * 5)
        # left half, right half — two halves of the very same disc
        p.drawPixmap(QRectF(cx - half - gap, cy - half + wob, half, d.height()), d, QRectF(0, 0, half, d.height()))
        p.drawPixmap(QRectF(cx + gap, cy - half - wob, half, d.height()), d, QRectF(half, 0, half, d.height()))
        if whole:
            # a light sweeping over the finished disc
            clip = QPainterPath()
            clip.addEllipse(QPointF(cx, cy), self.R, self.R)
            p.setClipPath(clip)
            sx = cx - self.R * 1.6 + ((self.t * 0.8) % 1.6) * self.R * 2
            g = QLinearGradient(sx - 30, cy - self.R, sx + 30, cy + self.R)
            g.setColorAt(0, QColor(255, 255, 255, 0))
            g.setColorAt(0.5, QColor(255, 255, 255, 140))
            g.setColorAt(1, QColor(255, 255, 255, 0))
            p.fillRect(QRectF(sx - 40, cy - self.R, 80, 2 * self.R), g)
            p.setClipping(False)
        for s in self.sparks:
            p.setOpacity(max(s["life"], 0))
            p.setPen(Qt.NoPen)
            p.setBrush(QColor(s["c"]))
            p.drawEllipse(QPointF(cx + s["x"], cy + s["y"]), 2.6, 2.6)
        p.setOpacity(1)


class Confetti(QWidget):
    """A burst of paws and hearts."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setAttribute(Qt.WA_TransparentForMouseEvents)
        self.paw = pix("paw.png")
        self.items = []
        self.timer = QTimer(self, interval=16, timeout=self._tick)

    def burst(self, n=90):
        w = self.width()
        cols = [C["pink"], C["cyan"], C["red"], C["warn"], C["ok"], "#FFFFFF"]
        for _ in range(n):
            self.items.append(dict(x=w / 2 + random.uniform(-60, 60), y=self.height() * 0.45,
                                   vx=random.uniform(-9, 9), vy=random.uniform(-15, -5), r=random.uniform(0, 360),
                                   vr=random.uniform(-9, 9), s=random.uniform(10, 22), c=random.choice(cols),
                                   kind=random.choice(["paw", "heart", "dot", "dot"]), life=1.0))
        self.timer.start()

    def _tick(self):
        for it in self.items:
            it["x"] += it["vx"]
            it["y"] += it["vy"]
            it["vy"] += 0.35
            it["vx"] *= 0.99
            it["r"] += it["vr"]
            it["life"] -= 0.007
        self.items = [it for it in self.items if it["life"] > 0 and it["y"] < self.height() + 40]
        if not self.items:
            self.timer.stop()
        self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        for it in self.items:
            p.save()
            p.setOpacity(max(it["life"], 0))
            p.translate(it["x"], it["y"])
            p.rotate(it["r"])
            s = it["s"]
            if it["kind"] == "paw":
                p.drawPixmap(QRectF(-s / 2, -s / 2, s, s), self.paw, QRectF(self.paw.rect()))
            elif it["kind"] == "heart":
                path = QPainterPath()
                path.moveTo(0, s * 0.3)
                path.cubicTo(-s * 0.6, -s * 0.2, -s * 0.2, -s * 0.6, 0, -s * 0.2)
                path.cubicTo(s * 0.2, -s * 0.6, s * 0.6, -s * 0.2, 0, s * 0.3)
                p.fillPath(path, QColor(it["c"]))
            else:
                p.setPen(Qt.NoPen)
                p.setBrush(QColor(it["c"]))
                p.drawRoundedRect(QRectF(-s / 2, -s / 4, s, s / 2), 3, 3)
            p.restore()


def glow(widget, color=C["pink"], pulse=True):
    eff = QGraphicsDropShadowEffect(widget, blurRadius=30, color=QColor(color), offset=QPointF(0, 0))
    widget.setGraphicsEffect(eff)
    if pulse:
        a = QVariantAnimation(widget, startValue=18.0, endValue=48.0, duration=1100, loopCount=-1,
                              easingCurve=QEasingCurve.InOutSine)
        a.valueChanged.connect(lambda v: eff.setBlurRadius(v))
        a.setKeyValueAt(0.5, 48.0)
        a.setEndValue(18.0)
        a.start()
        widget._glow_anim = a


def hard_shadow(widget, d=5):
    """The FurrOS card shadow: solid ink, no blur, down-right."""
    widget.setGraphicsEffect(QGraphicsDropShadowEffect(widget, blurRadius=0, color=QColor(C["ink"]),
                                                       offset=QPointF(d, d)))
    return widget


def label(text="", name=None, wrap=True):
    l = QLabel(text)
    if name:
        l.setObjectName(name)
    l.setWordWrap(wrap)
    return l


# ------------------------------------------------------------------ workers

class DownloaderUpdateWorker(QThread):
    def __init__(self, operation, combined, *args):
        super().__init__()
        self.operation = operation
        self.combined = combined
        self.args = args
        self.result = None
        self.error = None

    def run(self):
        try:
            self.result = self.operation(Path(sys.executable), *self.args, combined=self.combined)
        except Exception as exc:
            self.error = str(exc)


class FindWorker(QThread):
    found = Signal(object)
    failed = Signal(str, str, bool)

    def __init__(self, repo, tag, token, preview=False, channel=None):
        super().__init__()
        self.preview = preview
        self.channel = channel
        self.args = (repo, tag, token)

    def run(self):
        try:
            if self.preview or self.channel:
                from furros_dl_preview import bundled_channels, find_preview, unavailable
                version = bundled_channels().get(self.channel)
                if self.channel and version is None:
                    raise unavailable()
                self.found.emit(find_preview(version))
            else:
                self.found.emit(core.find_build(*self.args))
        except core.DLError as e:
            self.failed.emit(e.ru, e.en, e.need_token)


class JobWorker(QThread):
    progress = Signal(str, float, float, float)
    note = Signal(str, str)
    done = Signal(str)
    failed = Signal(str, str)

    def __init__(self, job_factory):
        super().__init__()
        self.factory = job_factory
        self.job = None
        self.last_progress = None
        self.stop_requested = False

    def report_progress(self, stage, done, total, speed):
        if stage != "wait-usb":
            self.last_progress = (stage, int(done), int(total))
        self.progress.emit(stage, done, total, speed)

    def run(self):
        try:
            self.job = self.factory(self.report_progress, self.note.emit)
            if self.stop_requested:
                self.job.stop()
            self.done.emit(self.job.run())
        except core.DLError as e:
            self.failed.emit(e.ru, e.en)
        except OSError as e:
            if e.errno == errno.ENOSPC:
                self.failed.emit("Закончилось место на диске. Освободи место в папке загрузки или выбери другую.",
                                 "The disk ran out of space. Free space in the download folder or choose another folder.")
            elif e.errno in (errno.EACCES, errno.EPERM, errno.EROFS):
                self.failed.emit("Папка загрузки недоступна для записи. Выбери папку, куда можно сохранять файлы.",
                                 "The download folder is not writable. Choose a folder where you can save files.")
            else:
                code = getattr(e, "winerror", None) or e.errno
                self.failed.emit(f"Не удалось прочитать или сохранить файл. Код: {code}.",
                                 f"Could not read or save a file. Error code: {code}.")
        except Exception as e:  # noqa: BLE001
            self.failed.emit(f"Неожиданная ошибка: {type(e).__name__}.",
                             f"Unexpected error: {type(e).__name__}.")

    def stop(self):
        self.stop_requested = True
        if self.job:
            self.job.stop()


class UsbScanWorker(QThread):
    found = Signal(object)
    failed = Signal(str, str)

    def run(self):
        try:
            self.found.emit(core.usb_disks())
        except core.DLError as error:
            self.failed.emit(error.ru, error.en)
        except (OSError, ValueError) as error:
            self.failed.emit(f"Не удалось найти флешки: {error}", f"Could not list USB drives: {error}")


class SavedDownloadWorker(QThread):
    def __init__(self, build, folder, expected):
        super().__init__()
        self.request = build, folder
        self.job = core.Job(build, folder, expected_sha256=expected)
        self.result = None
        self.cancelled = False

    def run(self):
        if self.cancelled:
            return
        try:
            status = self.job.inspect_saved()
        except (core.DLError, OSError):
            return
        if not self.cancelled:
            if status.iso or status.verified or status.pending:
                self.result = status

    def stop(self):
        self.cancelled = True
        self.job.stop()


class DemoBuild:
    has_offline = offline = False
    title, tag, iso_name, size = "FurrOS 1.0", "demo", "FurrOS-1.0-x86_64.iso", 2718859264
    pieces = ["FurrOS-1.0-x86_64.iso.part1", "FurrOS-1.0-x86_64.iso.part2"]


class DemoJob:
    """The same stages as core.Job with made-up numbers: for screenshots and checking the animations."""

    def __init__(self, build, folder, progress, note):
        self.b, self.progress, self.note, self._stop = build, progress, note, False
        self.folder = folder

    def stop(self):
        self._stop = True

    def run(self):
        size = self.b.size
        for i in range(0, 101):
            if self._stop:
                raise core.DLError("Остановлено", "Stopped")
            self.progress("download", size * i / 100, size, 9.5e6)
            time.sleep(0.07)
        self.note("Склеиваю части в один ISO…", "Joining the parts into one ISO…")
        for i in range(0, 101, 2):
            self.progress("join", size * i / 100, size, 0)
            time.sleep(0.06)
        self.note("Проверяю готовый ISO…", "Checking the finished ISO…")
        for i in range(0, 101, 4):
            self.progress("check", size * i / 100, size, 0)
            time.sleep(0.05)
        return os.path.join(self.folder, self.b.iso_name)


# ------------------------------------------------------------------ pages

class Page(QWidget):
    def __init__(self, win):
        super().__init__()
        self.win = win
        self._adaptive_rows = []
        self._normal_margins = None

    def adapt_row(self, row, *, centered=False):
        self._adaptive_rows.append((row, centered))

    def fit_to_viewport(self, width, height):
        layout = self.layout()
        if layout is None:
            return
        if self._normal_margins is None:
            self._normal_margins = layout.contentsMargins()
        if width < 820 or height < 540:
            margins = (24, 24, 24, 22)
        else:
            normal = self._normal_margins
            margins = (normal.left(), normal.top(), normal.right(), normal.bottom())
        layout.setContentsMargins(*margins)
        inner_width = max(1, width - margins[0] - margins[2])
        for row, centered in self._adaptive_rows:
            controls = [row.itemAt(i).widget() for i in range(row.count())]
            visible = [widget for widget in controls if widget is not None and not widget.isHidden()]
            horizontal = sum(widget.sizeHint().width() for widget in visible) + max(0, len(visible) - 1) * row.spacing()
            direction = QBoxLayout.Direction.TopToBottom if horizontal > inner_width else QBoxLayout.Direction.LeftToRight
            if row.direction() != direction:
                row.setDirection(direction)
                for widget in visible:
                    align = Qt.AlignHCenter if centered else Qt.AlignLeft
                    row.setAlignment(widget, align if direction == QBoxLayout.Direction.TopToBottom else Qt.AlignmentFlag(0))

    def enter(self):
        pass


class IntroPage(Page):
    """The opening scene: the three of them pop in one after another and introduce themselves."""

    BEATS = [
        ("lapa", "lapa-wave-ny.png", "Лапа", "Lapa", "Привет! Я Лапа 🐾 Сейчас мы вместе скачаем FurrOS — это быстрее, чем кажется!",
         "Hi! I'm Lapa 🐾 We're going to download FurrOS together — it's quicker than it looks!"),
        ("pixie", None, "Пикси", "Pixie", "А я Пикси. Пока всё качается, буду рассказывать интересное. Ну, или просто посижу рядом.",
         "And I'm Pixie. While it downloads I'll tell you cool stuff. Or just hang out here."),
        ("danyok", None, "Данёк", "Danyok", "А я склею кусочки образа в один. С лимоном получается быстрее, проверено 🍋",
         "And I'll glue the image pieces into one. It's faster with a lemon, tested 🍋"),
        ("lapa", "lapa-heart-ny.png", "Лапа", "Lapa", "Ну что, поехали? Жми, когда будешь готов!",
         "So, shall we? Click when you're ready!"),
    ]

    def __init__(self, win):
        super().__init__(win)
        self.lapa = Actor("lapa-wave-ny.png", 330, self)
        self.pixie = Actor("pixie.png", 100, self, head=0.23)
        self.danyok = Actor("danyok.png", 250, self, flip=True, head=0.62)
        for a in (self.lapa, self.pixie, self.danyok):
            a.hide()
        self.bubble = Bubble(self, width=400)
        self.bubble.hide()
        self.skip = QPushButton(T("Пропустить ›", "Skip ›"), self)
        self.skip.setObjectName("skip")
        self.skip.clicked.connect(self.finish)
        self.hint = label(T("нажми, чтобы продолжить", "click to continue"), "dim", wrap=False)
        self.hint.setParent(self)
        self.hint.setStyleSheet(f"color: {C['dim']}; font-size: 13px;")
        self.beat = -1
        self.pending = False
        self.last = 0.0
        # "click to continue" shows only when a click will really go on
        self.hint_timer = QTimer(self, interval=100, timeout=lambda: self.hint.setVisible(
            not self.pending and not self.bubble.typing()))
        self.hint_timer.start()

    def resizeEvent(self, _):
        self.skip.adjustSize()
        self.skip.move(self.width() - self.skip.width() - 24, 20)
        self.hint.adjustSize()
        self.hint.move((self.width() - self.hint.width()) // 2, self.height() - 34)

    def enter(self):
        self.beat = -1
        self.next()

    def mousePressEvent(self, _):
        self.next()

    def mouseDoubleClickEvent(self, _):
        pass  # Qt would deliver a fast double click as a second press: one click = one step

    def keyPressEvent(self, e):
        if e.key() in (Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space):
            self.next()
        elif e.key() == Qt.Key_Escape:
            self.finish()

    def next(self):
        now = time.monotonic()
        if self.pending or now - self.last < 0.35:
            return
        self.last = now
        if self.bubble.typing():
            return
        self.beat += 1
        if self.beat >= len(self.BEATS):
            return self.finish()
        who, image, ru_name, en_name, ru, en = self.BEATS[self.beat]
        w, h = self.width(), self.height()
        actor = getattr(self, who)
        if who == "lapa":
            if image:
                actor.set_image(image)
            end = QPoint(70, h - actor.height() - 34)
            if actor.isHidden():
                actor.slide_in(QPoint(-actor.width(), end.y()), end)
            else:
                actor.place(end)  # a new pose can be taller: stand on the same floor
                actor.hop()
        elif who == "pixie":
            actor.slide_in(QPoint(w + 40, h - actor.height() - 34), QPoint(w - actor.width() - 50, h - actor.height() - 34))
        else:
            x = (70 + self.lapa.width() + w - self.pixie.width() - 50) // 2 - actor.width() // 2
            actor.slide_in(QPoint(x, h + 20), QPoint(x, h - actor.height() - 34))
        # hide the old line right away: otherwise it flashes at the old speaker before the new one starts typing
        self.bubble.hide()
        self.bubble.lbl.setText("")
        self.pending = True
        QTimer.singleShot(250, self, lambda: (self.bubble.say(actor, T(ru_name, en_name), T(ru, en), who),
                                        setattr(self, "pending", False)))

    def finish(self):
        for a in (self.lapa, self.pixie, self.danyok):
            a.hide()
        self.bubble.hide()
        self.win.show_page("setup")


class EditionCheck(QCheckBox):
    def paintEvent(self, event):
        super().paintEvent(event)
        if self.isChecked():
            painter = QPainter(self)
            painter.setRenderHint(QPainter.Antialiasing)
            painter.setPen(QPen(QColor(C["ink"]), 3, Qt.SolidLine, Qt.RoundCap))
            y = self.height() // 2
            painter.drawLine(7, y, 11, y + 4)
            painter.drawLine(11, y + 4, 19, y - 5)
            painter.end()


class SetupPage(Page):
    def __init__(self, win):
        super().__init__(win)
        self.lapa = Actor("lapa-hoodie-ny.png", 300, self)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 46, 56, 40)
        self.title = label("FurrOS 1.0", "title")
        outer.addWidget(self.title)
        self.base_title = label(T("Выбери основу FurrOS", "Choose your FurrOS base"), "dim")
        self.base_title.hide()
        outer.addWidget(self.base_title)
        outer.addSpacing(22)
        self.title_space = outer.itemAt(outer.count() - 1).spacerItem()
        self.card = QWidget()
        self.card.setObjectName("card")
        self.card.setMaximumWidth(560)
        self.card.setAttribute(Qt.WA_StyledBackground)
        hard_shadow(self.card)
        cl = QVBoxLayout(self.card)
        cl.setContentsMargins(24, 20, 24, 22)
        cl.setSpacing(10)
        if getattr(self.win.args, "combined", False):
            release_label = label(T("Канал выпуска", "Release channel"), "dim")
            self.channels = ChannelPicker()
            release_label.setBuddy(self.channels)
            self.channels.setAccessibleName(release_label.text())
            from furros_dl_preview import bundled_channels
            for channel, version in bundled_channels().items():
                title = (T("Стабильный · {0}", "Stable · {0}") if channel == "stable"
                         else T("Предрелизный · {0}", "Preview · {0}"))
                self.channels.addItem(title.format(version.removeprefix("1.0-beta.")), channel)
            self.channels.setCurrentIndex(self.channels.findData(self.win.channel))
            self.channels.currentIndexChanged.connect(self.change_channel)
            if self.channels.count() == 1:
                release_label.setText(self.channels.currentText())
                self.channels.hide()
            cl.addWidget(release_label)
            cl.addWidget(self.channels)
            self.retry_release = QPushButton(T("Попробовать снова", "Try again"))
            self.retry_release.clicked.connect(self.win.find_build)
            self.retry_release.hide()
            cl.addWidget(self.retry_release)
        self.bases = QWidget()
        choices = QHBoxLayout(self.bases)
        choices.setContentsMargins(0, 0, 0, 0)
        self.base_buttons = {}
        for key, name, hint in [
            ("ubuntu", "Ubuntu LTS", T("Проще для новичков. Стабильная база и долгий срок поддержки.",
                                       "Beginner-friendly, with long-term support.")),
            ("arch", "Arch Linux", T("Свежие пакеты и больше контроля для тех, кто любит настраивать систему.",
                                     "Latest packages and more control for hands-on users.")),
        ]:
            column = QVBoxLayout()
            button = QPushButton(name)
            button.setCheckable(True)
            button.clicked.connect(lambda _, base=key: self.select_base(base))
            self.base_buttons[key] = button
            column.addWidget(button)
            column.addWidget(label(hint, "dim"))
            column.addStretch()
            choices.addLayout(column, 1)
        self.bases.hide()
        cl.addWidget(self.bases)
        self.build = label(T("Ищу свежую сборку…", "Looking for the latest build…"), "stage")
        cl.addWidget(self.build)
        self.size = label("", "dim")
        cl.addWidget(self.size)
        self.saved = label("", "dim")
        self.saved.hide()
        cl.addWidget(self.saved)
        self.offline = EditionCheck(T("Offline · Установить без интернета", "Offline · Install without internet"))
        self.offline.setToolTip(T("Офлайн-образ включает Xfce и Firefox. Обычный образ скачивает пакеты при установке.",
                                  "The offline image includes Xfce and Firefox. The standard image downloads packages during installation."))
        self.offline.hide()
        self.offline.toggled.connect(self.select_variant)
        cl.addWidget(self.offline)
        self.edition_hint = label("", "dim")
        self.edition_hint.hide()
        cl.addWidget(self.edition_hint)
        cl.addSpacing(6)
        cl.addWidget(label(T("Куда сохранить ISO", "Where to save the ISO"), "dim"))
        row = QHBoxLayout()
        default_folder = Path.home() / ("Downloads" if (Path.home() / "Downloads").exists() else "")
        self.folder = QLineEdit(self.win.settings.value("downloadFolder", str(default_folder), type=str))
        pick = QPushButton(T("Выбрать…", "Browse…"))
        pick.clicked.connect(self.choose)
        row.addWidget(self.folder, 1)
        row.addWidget(pick)
        cl.addLayout(row)
        outer.addWidget(self.card)
        outer.addSpacing(26)
        self.action_space = outer.itemAt(outer.count() - 1).spacerItem()
        self.go = QPushButton(T("Скачать FurrOS", "Download FurrOS"))
        self.go.setObjectName("go")
        self.go.setEnabled(False)
        self.go.setCursor(Qt.PointingHandCursor)
        self.go.clicked.connect(self.start)
        glow(self.go)
        outer.addWidget(self.go, 0, Qt.AlignLeft)
        self.local_iso = QPushButton(T("Выбрать скачанный ISO…", "Use an existing ISO…"))
        self.local_iso.setEnabled(False)
        self.local_iso.clicked.connect(self.choose_iso)
        options = QHBoxLayout()
        options.addWidget(self.local_iso)
        self.compatibility = None
        if WINDOWS and not self.win.args.demo and not getattr(self.win.args, "preview", False):
            from furros_dl_nousb_ui import TEXT, translation

            self.compatibility = QPushButton(translation(TEXT, "title", LANG))
            self.compatibility.clicked.connect(self.open_compatibility)
            self.compatibility.setVisible(getattr(self.win, "channel", None) != "preview")
            options.addWidget(self.compatibility)
        options.addStretch()
        outer.addLayout(options)
        self.adapt_row(options)
        if WINDOWS and not self.win.args.demo:
            from furros_dl_repair_ui import add_repair
            add_repair(self, outer, LANG, T)
        args = self.win.args
        from furros_dl_update import COMBINED_PUBLISHER_SHA256
        combined_updates = not getattr(args, "combined", False) or bool(COMBINED_PUBLISHER_SHA256)
        if (WINDOWS and getattr(sys, "frozen", False) and args.repo == core.REPO and combined_updates
                and not (args.demo or args.preview or args.tag or args.sha256)):
            self.downloader_update = QPushButton(T("Проверить обновления загрузчика", "Check for downloader updates"))
            self.downloader_update.clicked.connect(self.check_downloader_update)
            outer.addWidget(self.downloader_update, 0, Qt.AlignLeft)
        self.update_worker = None
        self.checked_at_startup = False
        self.silent_check = False
        outer.addStretch()
        self.bubble = Bubble(self, width=300)
        self.bubble.hide()
        self.scan = None
        self.scan_timer = QTimer(self)
        self.scan_timer.setSingleShot(True)
        self.scan_timer.timeout.connect(self.scan_saved)
        self.folder.textChanged.connect(self.folder_changed)

    def check_downloader_update(self):
        from furros_dl_update import check

        self.run_downloader_update(check)

    def run_downloader_update(self, operation, *args):
        if self.update_worker is not None:
            return
        self.downloader_update.setEnabled(False)
        if args:
            self.setEnabled(False)
        self.update_worker = DownloaderUpdateWorker(operation, getattr(self.win.args, "combined", False), *args)
        self.update_worker.finished.connect(self.finish_downloader_update)
        self.update_worker.start()

    def finish_downloader_update(self):
        from furros_dl_update import install

        worker = self.update_worker
        self.update_worker = None
        silent, self.silent_check = self.silent_check, False
        self.downloader_update.setEnabled(True)
        if worker.operation == install:
            self.setEnabled(True)
        elif self.win.current is not self or (silent and (worker.error is not None or worker.result is None)):
            return
        if worker.error is not None:
            dialog = QMessageBox(QMessageBox.Warning, "FurrOS Downloader",
                                 T("Обновление загрузчика не удалось.", "The downloader update failed."),
                                 QMessageBox.Ok, self)
            dialog.setDetailedText(worker.error)
            dialog.exec()
        elif worker.operation == install:
            self.win.close()
        elif worker.result is None:
            QMessageBox.information(self, "FurrOS Downloader",
                                    T("Новых выпусков загрузчика нет.", "There is no newer downloader release."))
        else:
            update = worker.result
            answer = QMessageBox.question(
                self, "FurrOS Downloader",
                T(f"Скачать и запустить версию {update.version}? Предыдущая версия останется в той же папке.",
                  f"Download and launch version {update.version}? The previous version will remain in the same folder."),
                QMessageBox.Yes | QMessageBox.No, QMessageBox.No,
            )
            if answer == QMessageBox.Yes:
                self.run_downloader_update(install, update)

    def fit_to_viewport(self, width, height):
        super().fit_to_viewport(width, height)
        # Keep the primary action close to the edition selector on small screens.
        compact = height < 780
        short = height < 600
        if compact:
            side = 20 if width < 820 else 38
            self.layout().setContentsMargins(side, 10 if short else 20, side, 20)
        self.title.setVisible(not short)
        self.title_space.changeSize(0, 0 if short else 6 if compact else 22)
        self.action_space.changeSize(0, 10 if compact else 26)
        self.layout().invalidate()
        self.card.layout().setSpacing(6 if compact else 10)
        card_margins = (16, 12, 16, 14) if compact else (24, 20, 24, 22)
        self.card.layout().setContentsMargins(*card_margins)
        self.fit_card()

    def fit_card(self):
        # Qt calculates the scroll page height using the full viewport width.
        # The card has a narrower maximum, so its translated hints wrap sooner.
        margins = self.layout().contentsMargins()
        width = min(self.card.maximumWidth(), self.width() - margins.left() - margins.right())
        if width > 0:
            height = self.card.layout().totalHeightForWidth(width)
            if height > 0 and height != self.card.minimumHeight():
                self.card.setMinimumHeight(height)

    def event(self, event):
        if event.type() == QEvent.Type.LayoutRequest and hasattr(self, "card"):
            self.fit_card()
        return super().event(event)

    def lapa_spot(self):
        return QPoint(self.width() - self.lapa.width() - 50, self.height() - self.lapa.height() - 24)

    def room_for_lapa(self):
        right = self.layout().contentsMargins().left() + self.card.maximumWidth()
        return self.width() - right >= max(self.lapa.width() + 70, self.bubble.preferred_width + 40)

    def resizeEvent(self, _):
        self.fit_card()
        if not self.room_for_lapa():
            self.lapa.hide()
            self.bubble.hide()
            return
        self.lapa.show()
        end = self.lapa_spot()
        if self.lapa.home != end:
            # A resize during the entrance must not move Lapa back off-screen.
            for animation in self.lapa.findChildren(QPropertyAnimation):
                if animation.propertyName() == b"pos":
                    animation.stop()
            self.lapa.place(end)
        if self.bubble.isVisible():
            self.bubble.aim(self.lapa)

    def enter(self):
        if self.room_for_lapa():
            end = self.lapa_spot()
            self.lapa.slide_in(QPoint(self.width() + 10, end.y()), end)
        else:
            self.lapa.hide()
            self.bubble.hide()
        if hasattr(self, "downloader_update") and not self.checked_at_startup:
            self.checked_at_startup = True
            self.silent_check = True
            self.check_downloader_update()
        if self.win.build is None:
            self.win.find_build()
        else:
            self.show_build(self.win.build)

    def leave(self):
        self.scan_timer.stop()
        if self.scan and self.scan.isRunning():
            self.scan.stop()

    def select_base(self, base):
        self.win.resume_on_open = False
        self.win.build = self.win.ubuntu_build if base == "ubuntu" else self.win.arch_build
        self.show_build(self.win.build)

    def change_channel(self, _):
        self.win.channel = self.channels.currentData()
        self.win.resume_on_open = False
        self.win.build = None
        self.win.arch_build = None
        self.win.ubuntu_build = None
        self.win.find_build()

    def loading_channel(self):
        self.leave()
        if self.compatibility is not None:
            self.compatibility.setVisible(self.win.channel != "preview")
        self.channels.setEnabled(False)
        self.retry_release.hide()
        self.bases.hide()
        self.base_title.hide()
        self.build.setText(T("Проверяю доступность выпуска…", "Checking release availability…"))
        self.size.clear()
        self.saved.hide()
        self.offline.hide()
        self.edition_hint.hide()
        self.bubble.hide()
        self.go.setEnabled(False)
        self.local_iso.setEnabled(False)

    def channel_failed(self, ru, en, _):
        self.build.setText(T(ru, en))
        self.retry_release.show()

    def show_build(self, b):
        choice = getattr(self.win, "ubuntu_build", None) is not None
        self.bases.setVisible(choice)
        self.base_title.setVisible(choice)
        for key, button in self.base_buttons.items():
            button.setChecked(key == getattr(b, "base", "arch"))

        self.build.setText(f"{b.title}")
        self.show_size(b)
        self.offline.blockSignals(True)
        self.offline.setChecked(b.offline)
        self.offline.blockSignals(False)
        self.go.setEnabled(True)
        self.local_iso.setEnabled(not self.win.args.demo)
        self.queue_scan()
        QTimer.singleShot(500, self, lambda: self.build_found_tip(b))

    def build_found_tip(self, build):
        if self.win.current is self and self.win.build is build and self.room_for_lapa():
            self.bubble.say(self.lapa, T("Лапа", "Lapa"),
                            T("Сборка нашлась! Выбери папку и жми кнопку.",
                              "Found the build! Pick a folder and press the button."))

    def show_size(self, b):
        dialog = getattr(self.win, "compatibility_dialog", None)
        if dialog is not None:
            dialog.update_size(b.size)
        only = getattr(b, "offline_only", False)
        choice = b.has_offline and not only and self.win.args.sha256 is None
        self.offline.setVisible(choice)
        self.edition_hint.setVisible(choice or only)
        if only:
            hint = T("Offline · Xfce и Firefox уже в образе. Интернет при установке не нужен.",
                     "Offline · Xfce and Firefox are included. No internet required for installation.")
        elif b.offline:
            hint = T("Мало места на флешке? Сними галочку, чтобы скачать Lite без пакетов.",
                     "Short on USB space? Uncheck for Lite. Packages download during installation.")
        else:
            hint = T("Lite · Для загрузки пакетов при установке понадобится интернет.",
                     "Lite · Internet required to download packages during installation.")
        self.edition_hint.setText(hint)
        self.size.setText(F("size", core.human(b.size, RU), len(b.pieces)))

    def select_variant(self, offline):
        self.win.resume_on_open = False
        try:
            self.win.build = self.win.build.select_variant(offline)
        except core.DLError as error:
            self.offline.setChecked(False)
            self.win.show_page("error", error.ru, error.en)
            return
        self.win.arch_build = self.win.build
        self.show_size(self.win.build)
        self.queue_scan()

    def folder_path(self):
        return self.folder.text().strip() or "."

    def open_compatibility(self):
        size = getattr(self.win.build, "size", None)
        self.win.open_compatibility(size)

    def folder_changed(self, *_):
        self.win.resume_on_open = False
        self.queue_scan()

    def scan_request(self):
        return self.win.build, self.folder_path()

    def queue_scan(self, *_):
        if not self.win.build or self.win.args.demo or self.win.close_timer.isActive():
            return
        self.go.setText(T("Скачать FurrOS", "Download FurrOS"))
        self.saved.setText(T("Ищу сохранённую загрузку и сверяю SHA-256…", "Looking for saved downloads and checking SHA-256…"))
        self.saved.show()
        if self.scan and self.scan.isRunning():
            self.scan.stop()
        self.scan_timer.start(250)

    def scan_saved(self):
        if self.win.current is not self or not self.win.build or (self.scan and self.scan.isRunning()):
            return
        build, folder = self.scan_request()
        self.scan = SavedDownloadWorker(build, folder, self.win.args.sha256)
        self.scan.finished.connect(self.show_saved)
        self.scan.start()

    def show_saved(self):
        if (self.win.close_timer.isActive() or self.win.current is not self
                or not self.win.build or self.sender() is not self.scan):
            return
        if self.scan.cancelled or self.scan.request != self.scan_request():
            self.scan_timer.start(0)
            return
        if self.scan.result is None:
            self.saved.hide()
            return
        status = self.scan.result
        if status.iso:
            self.saved.setText(T("Найден готовый ISO. SHA-256 совпадает.", "Found the ISO. Its SHA-256 matches."))
            self.go.setText(T("Использовать скачанный ISO", "Use the downloaded ISO"))
        else:
            lines = []
            if status.verified:
                ru, en = core.human(status.verified), core.human(status.verified, False)
                lines.append(T("Части проверены по SHA-256: {0}", "Parts verified by SHA-256: {0}").format(ru if RU else en))
            if status.pending:
                ru, en = core.human(status.pending), core.human(status.pending, False)
                lines.append(T("Сохранено для докачки: {0}", "Saved for resuming: {0}").format(ru if RU else en))
            self.saved.setText("\n".join(lines))
            self.go.setText(T("Продолжить загрузку", "Resume download"))
        self.saved.show()
        if self.win.resume_on_open:
            self.start()

    def choose(self):
        d = QFileDialog.getExistingDirectory(self, T("Папка для ISO", "Folder for the ISO"), self.folder.text())
        if d:
            self.folder.setText(d)

    def start(self):
        self.win.resume_on_open = False
        self.win.folder = self.folder_path()
        if not self.win.args.demo:
            self.win.settings.setValue("downloadFolder", str(Path(self.win.folder).resolve()))
            self.win.settings.setValue("resumeDownload", True)
            self.win.settings.setValue("resumeRepository", self.win.args.repo)
            self.win.settings.setValue("resumeTag", self.win.build.tag)
            if self.win.args.sha256 is None:
                base = getattr(self.win.build, "base", "arch")
                self.win.settings.setValue("resumeBase", base)
                if base == "arch":
                    self.win.settings.setValue("offline", self.win.build.offline)
        self.win.start_job()

    def choose_iso(self):
        path, _ = QFileDialog.getOpenFileName(self, T("Выбери ISO FurrOS", "Choose a FurrOS ISO"),
                                              self.folder.text(), "ISO (*.iso)")
        if path:
            self.win.start_job(local_iso=path)


class DownloadPage(Page):
    def __init__(self, win):
        super().__init__(win)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 44, 56, 30)
        self.stage = label("", "stage")
        outer.addWidget(self.stage)
        self.pct = label("0%", "big")
        outer.addWidget(self.pct)
        self.bar = PawBar()
        outer.addWidget(self.bar)
        row = QHBoxLayout()
        self.info = label("", "dim")
        row.addWidget(self.info, 1)
        self.stop = QPushButton(T("Пауза", "Pause"))
        self.stop.clicked.connect(self.win.stop_job)
        hard_shadow(self.stop, 4)
        row.addWidget(self.stop, 0, Qt.AlignTop)
        outer.addLayout(row)
        self.note = label("", "dim")
        self.note.setStyleSheet(f"color: {C['warn']}; font-size: 14px;")
        outer.addWidget(self.note)
        # Clip all decorative animation to the remaining space below the controls.
        self.scene = QWidget(self)
        self.scene.setMinimumSize(0, 0)
        outer.addWidget(self.scene, 1)
        self.lapa = Actor("lapa-timer-ny.png", 210, self.scene)
        self.pixie = Actor("pixie.png", 80, self.scene, head=0.23)
        self.danyok = Actor("danyok.png", 200, self.scene, flip=True, head=0.62)
        self.danyok.hide()
        self.disc = DiscMerge(self.scene)
        self.disc.hide()
        self.tip = Bubble(self.scene)
        self.tip.hide()
        self.tips = list(TIPS)
        random.shuffle(self.tips)
        self.tip_timer = QTimer(self, interval=10000, timeout=self.next_tip)
        self.mode = None
        self.speeds = []
        self.scene.installEventFilter(self)

    def eventFilter(self, obj, event):
        if event.type() == QEvent.Type.Resize and obj is getattr(self, "scene", None):
            self.arrange_scene()
        return super().eventFilter(obj, event)

    def arrange_scene(self):
        sp = self.spots()
        for name in ("pixie", "danyok", "lapa", "disc"):
            actor = getattr(self, name)
            if name == "disc":
                actor.move(sp[name])
            else:
                actor.place(sp[name])
            active = name in ("pixie", "lapa") or self.mode == "join"
            space = sp[name].y() >= 0 and sp[name].x() >= 0 and sp[name].x() + actor.width() <= self.scene.width()
            if name == "pixie":
                space = space and self.scene.width() >= 470
            if name in ("disc", "danyok"):
                space = space and self.scene.width() >= 780
            actor.setVisible(active and space)
        if not self.tip.isHidden():
            actor = self.danyok if self.mode == "join" else self.pixie
            self.tip.aim(actor)
            if actor.isHidden() or self.tip.y() < 0 or self.tip.width() > self.scene.width():
                self.tip.hide()

    def say_tip(self, actor, *args):
        if actor.isHidden() or not self.isVisible():
            return
        self.tip.say(actor, *args)
        if self.tip.y() < 0:
            self.tip.hide()

    def spots(self):
        """The cast in one row on the floor: Pixie on the left, the disc, Danyok, Lapa on the right."""
        h, w = self.scene.height(), self.scene.width()
        return dict(pixie=QPoint(30, h - self.pixie.height() - 24),
                    disc=QPoint(int(w * 0.30), h - self.disc.height() - 60),
                    danyok=QPoint(int(w * 0.56), h - self.danyok.height() - 24),
                    lapa=QPoint(w - self.lapa.width() - 40, h - self.lapa.height() - 24))

    def enter(self, build=None):
        self.mode = None
        self.speeds.clear()
        self.download_title = T("Скачиваю FurrOS", "Downloading FurrOS")
        if build is not None and build.has_offline:
            edition = "Offline" if build.offline else "Lite"
            self.download_title = f"{self.download_title} · {edition}"
        self.bar.set_value(0)
        self.pct.setText("0%")
        self.note.setText("")
        self.info.setText(T("Подключаюсь…", "Connecting…"))
        self.stage.setText(self.download_title)
        self.lapa.set_image("lapa-timer-ny.png")
        self.danyok.hide()
        self.disc.hide()
        sp = self.spots()
        self.arrange_scene()
        if not self.pixie.isHidden():
            self.pixie.slide_in(QPoint(-200, sp["pixie"].y()), sp["pixie"])
        QTimer.singleShot(1200, self, self.next_tip)
        self.tip_timer.start()
        self.stop.setEnabled(True)

    def next_tip(self):
        if self.mode not in (None, "download") or self.win.usb_writing:
            return
        ru, en = self.tips.pop(0)
        self.tips.append((ru, en))
        self.say_tip(self.pixie, T("Пикси", "Pixie"), T(ru, en), "pixie")
        self.pixie.hop(18)

    def on_progress(self, stage, done, total, speed):
        done = max(0, min(done, total))
        frac = done / total if total else 0
        if stage != self.mode:
            self.mode = stage
            self.set_mode(stage)
        if stage == "download":
            self.speeds = (self.speeds + [speed])[-25:] if speed else self.speeds
            avg = sum(self.speeds) / len(self.speeds) if self.speeds else 0
            left = (total - done) / avg if avg else 0
            eta = F("eta", int(left // 60), int(left % 60)) if avg else ""
            self.info.setText(f"{core.human(done, RU)} / {core.human(total, RU)}"
                              + (f" · {core.human(avg, RU)}/{F('sec')}" if avg else "") + eta)
        else:
            suffix = T(f" · без ответа {int(speed)} с", f" · no response for {int(speed)} s") if stage == "wait-usb" else ""
            self.info.setText(f"{core.human(done, RU)} / {core.human(total, RU)}{suffix}")
        self.bar.set_value(frac)
        self.pct.setText(f"{int(frac * 100)}%")
        if stage == "join":
            self.disc.set_value(frac)

    def set_mode(self, stage):
        if stage != "download":
            self.note.clear()
        if stage == "download":
            self.stage.setText(self.download_title)
            self.lapa.set_image("lapa-timer-ny.png")
        elif stage == "join":
            self.stage.setText(T("Данёк склеивает части в один ISO", "Danyok is gluing the parts into one ISO"))
            self.lapa.set_image("lapa-heart-ny.png")
            self.tip.hide()
            sp = self.spots()
            self.lapa.place(sp["lapa"])  # the new pose has another height: keep her on the floor
            self.disc.show()
            self.danyok.slide_in(QPoint(sp["danyok"].x(), self.scene.height() + 10), sp["danyok"])
            QTimer.singleShot(500, self, lambda: self.say_tip(self.danyok, T("Данёк", "Danyok"),
                                                        T("Кусочек к кусочку… Лимон, не подведи! 🍋",
                                                          "Piece by piece… Lemon, don't let me down! 🍋"), "danyok"))
        elif stage == "check":
            self.stage.setText(T("Проверяю ISO перед записью", "Checking the ISO before writing") if self.win.usb_writing
                               else T("Проверяю, что всё скачалось без ошибок", "Checking that everything arrived intact"))
            self.lapa.set_image("lapa-sip-ny.png")
            self.lapa.place(self.spots()["lapa"])
            self.tip.hide()
            self.disc.set_value(1.0)
        elif stage == "write":
            self.stage.setText(T("Записываю на флешку — не вынимай её", "Writing to the stick — don't unplug it"))
            self.lapa.set_image("lapa-timer-ny.png")
            self.lapa.place(self.spots()["lapa"])
        elif stage == "verify-usb":
            self.stage.setText(T("Проверяю записанную флешку", "Verifying the written USB stick"))
        elif stage == "prepare-usb":
            self.stage.setText(T("Ожидаю права администратора и готовлю флешку", "Waiting for administrator approval and preparing the USB drive"))
        elif stage == "recover-usb":
            self.stage.setText(T("Сбрасываю разметку флешки и повторяю запись", "Resetting the USB partition table and retrying"))
        elif stage == "reopen-usb":
            self.stage.setText(T("Переподключаюсь к выбранной флешке", "Reopening the selected USB stick"))
        elif stage == "repair-usb":
            self.stage.setText(T("Перезаписываю блоки, которые не прошли проверку", "Rewriting blocks that failed verification"))
        elif stage == "wait-usb":
            self.stage.setText(T("Windows ждёт ответа от флешки — не вынимай её", "Windows is waiting for the USB stick — don't unplug it"))
        self.arrange_scene()
        self.lapa.hop()

    def on_note(self, ru, en):
        text = T(ru, en)
        if en.startswith("Connection"):
            self.note.setText("⚠ " + text)
        elif en.startswith(("Checking ISO download mirrors", "Available mirrors", "Source speeds")):
            self.note.setText(text)
        else:
            self.note.setText("")

    def leave(self):
        self.tip_timer.stop()
        self.tip.hide()


class LivePage(Page):
    """Prepare a desktop boot without opening Windows partition tools."""
    def __init__(self, win):
        super().__init__(win)
        self.job = None
        self.restart = False
        box = QVBoxLayout(self)
        box.setContentsMargins(52, 48, 52, 32)
        box.setSpacing(16)
        self.title = label("", "title")
        box.addWidget(self.title)
        box.addWidget(label(T("Разметка в установщике FurrOS", "Partition in the FurrOS installer"), "stage"))
        box.addWidget(label(T(
            "После перезагрузки откроется рабочий стол Live со стандартным установщиком. "
            "Выбери «Рядом с Windows» или ручную разметку. Проверь диск и разделы перед применением.",
            "The Live desktop starts the standard installer. Choose alongside Windows or manual partitioning. "
            "Check the disk and partitions before applying changes.")))
        warning = label(T("Режим «Весь диск» удалит Windows и файлы на выбранном диске. Сделай резервную копию.",
                          "Whole disk mode erases Windows and files on the selected disk. Back up your files."))
        warning.setStyleSheet("color: #FFD396")
        box.addWidget(warning)
        self.status = label("")
        box.addWidget(self.status)
        from furros_dl_nousb_ui import TEXT, translation

        self.compatibility = QPushButton(translation(TEXT, "title", LANG))
        self.compatibility.clicked.connect(lambda: self.win.open_compatibility(self.win.build.size))
        self.compatibility.hide()
        box.addWidget(self.compatibility, 0, Qt.AlignLeft)
        box.addStretch()
        self.consent = QCheckBox(T("Работа сохранена, можно перезагрузить ПК", "Work saved, ready to restart"))
        box.addWidget(self.consent)
        row = QHBoxLayout()
        self.back = QPushButton(T("Назад", "Back"))
        self.back.clicked.connect(lambda: self.win.show_page("done"))
        self.go = QPushButton()
        self.go.setObjectName("go")
        self.go.clicked.connect(self.proceed)
        self.consent.toggled.connect(self.go.setEnabled)
        row.addWidget(self.back)
        row.addStretch()
        row.addWidget(self.go)
        self.adapt_row(row)
        box.addLayout(row)

    def enter(self):
        self.restart = False
        self.compatibility.hide()
        self.title.setText(T("Запуск FurrOS Live", "Start FurrOS Live"))
        self.status.setText(T(
            "Мастер проверит ISO в C:\\FurrOS или скопирует его туда и подготовит загрузчик в EFI. "
            "Размеры разделов Windows не изменятся.",
            "The wizard verifies or copies the ISO in C:\\FurrOS and prepares the EFI loader. Windows partitions stay the same size."))
        import furros_dl_live as live
        if live.candidate(live.DEST):
            self.status.setText(self.status.text() + "\n" + T(
                "Если выбрана другая сборка, при подготовке мастер заменит старый образ Live и его EFI-загрузчик после проверки обоих файлов.",
                "If you selected a different build, preparation replaces the previous Live ISO and EFI loader after verifying both files."))
        self.consent.hide()
        self.consent.setChecked(False)
        self.go.setText(T("Подготовить Live", "Prepare Live"))
        self.go.show()
        self.go.setEnabled(True)

    def proceed(self):
        import furros_dl_live as live
        from furros_dl_boot_ui import BootWorker
        if self.job or (self.restart and not self.consent.isChecked()):
            return
        self.win.live_busy = True
        self.back.setEnabled(False)
        self.consent.setEnabled(False)
        self.go.setEnabled(False)
        self.status.setText(T("Проверяю файлы загрузки…", "Checking boot files…"))
        self.job = BootWorker(self, live.launch, self.win.iso, LANG,
                              action="--restart-live" if self.restart else "--stage-live")
        self.job.finished.connect(self.finished)
        self.job.start()

    def finished(self):
        import furros_dl_live as live
        job, self.job = self.job, None
        code = job.result
        job.deleteLater()
        self.win.live_busy = False
        self.back.setEnabled(True)
        self.consent.setEnabled(True)
        self.consent.setChecked(False)
        if code == 410 and live.DIRECT:
            self.restart = True
            self.title.setText(T("Live готов к запуску", "Live is ready"))
            self.status.setText(T("Сохрани работу. Мастер выберет FurrOS на одну перезагрузку через UEFI.",
                                  "Save your work. The wizard selects FurrOS for one UEFI boot."))
            self.consent.show()
            self.go.setText(T("Перезагрузиться в FurrOS", "Restart into FurrOS"))
        elif code == 411:
            self.status.setText(T("Перезагрузка в FurrOS…", "Restarting into FurrOS…"))
            self.go.hide()
            self.consent.hide()
        elif code == 410:
            self.status.setText(T("Для ручного запуска выбери ", "For manual boot select ") +
                                r"UEFI → Boot from File → EFI\FurrOS-Live\live.efi")
            self.go.hide()
            self.consent.hide()
        elif code in (412, live.RECOVERY_INCOMPLETE):
            self.status.setText(T(
                "Не удалось подтвердить перезагрузку в FurrOS. Перед перезагрузкой проверь порядок загрузки UEFI. "
                "При необходимости выбери Windows Boot Manager в разовом меню загрузки.",
                "The restart into FurrOS could not be verified. Check UEFI boot order before restarting. "
                "If needed, select Windows Boot Manager in the one-time boot menu."))
            if code == live.RECOVERY_INCOMPLETE:
                self.status.setText(T(
                    "Не удалось завершить восстановление после ошибки. Вернись к образу. "
                    "Перед повторной подготовкой Live обратись в поддержку и проверь порядок загрузки UEFI.",
                    "Recovery did not complete after an error. Return to the ISO. "
                    "Contact support and check UEFI boot order before preparing Live again."))
            self.go.hide()
            self.consent.hide()
            self.compatibility.show()
        else:
            messages = {
                1223: T("Запуск отменён.", "Cancelled."),
                2: T("Мастер не подтвердил условия запуска или подготовленные файлы. Проверь совместимость и SHA-256 образа.",
                     "Boot conditions or staged files could not be confirmed. Check compatibility and the ISO SHA-256."),
            }
            self.status.setText(messages.get(code, T(
                "Ошибка подготовки Live. Проверь совместимость и доступность ISO. Флешку можно записать с предыдущего экрана.",
                "Live preparation failed. Check compatibility and that the ISO is available. You can write a USB from the previous screen.")))
            self.compatibility.setVisible(code != 1223)
            self.go.setEnabled(not self.restart)
        self.win.page_frames["live"].fit_contents()


class DonePage(Page):
    def __init__(self, win):
        super().__init__(win)
        self.windows_written = False
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 44, 56, 30)
        self.title = label(T("Готово! 🎉", "Done! 🎉"), "title")
        outer.addWidget(self.title, 0, Qt.AlignHCenter)
        self.path = label("", "dim")
        self.path.setAlignment(Qt.AlignHCenter)
        outer.addWidget(self.path)
        self.next_steps = label("", "dim")
        self.next_steps.setAlignment(Qt.AlignHCenter)
        self.next_steps.setTextInteractionFlags(Qt.TextSelectableByMouse)
        outer.addWidget(self.next_steps)
        outer.addStretch()
        row = QHBoxLayout()
        row.addStretch()
        self.open = QPushButton(T("Открыть папку", "Open folder"))
        self.open.clicked.connect(lambda: QDesktopServices.openUrl(QUrl.fromLocalFile(self.win.folder)))
        self.live_check = None
        self.live_ready = False
        self.install_here = QPushButton(T("Запустить FurrOS Live без флешки",
                                          "Start FurrOS Live without USB"))
        self.install_here.setObjectName("go")
        self.install_here.hide()
        self.install_here.clicked.connect(self.prepare_live)
        outer.addWidget(self.install_here, 0, Qt.AlignHCenter)
        self.usb = QPushButton(T("Записать на флешку", "Write to a USB stick"))
        self.usb.setObjectName("go")
        self.usb.clicked.connect(lambda: self.win.show_page("usb"))
        boot_label = T("Как загрузиться с флешки", "USB boot instructions")
        self.boot = QPushButton(boot_label)
        self.boot.setObjectName("go")
        self.boot.clicked.connect(self.open_boot_guide)
        self.boot.hide()
        close = QPushButton(T("Закрыть", "Close"))
        close.clicked.connect(self.win.close)
        for b in (self.open, self.usb, self.boot, close):
            row.addWidget(b)
        row.addStretch()
        outer.addLayout(row)
        self.adapt_row(row, centered=True)
        self.actions = row
        self.actors = [Actor("lapa-wave-ny.png", 250, self), Actor("pixie.png", 80, self, head=0.23), Actor("danyok.png", 210, self)]
        for a in self.actors:
            a.hide()
        self.confetti = Confetti(self)

    def resizeEvent(self, _):
        self.confetti.setGeometry(self.rect())
        for actor, spot in zip(self.actors, self.actor_spots()):
            if actor.isVisible():
                actor.place(spot)

    def actor_spots(self):
        w, h = self.width(), self.height()
        xs = [w // 2 - 330, w // 2 + 170, w // 2 - 70]
        xs = [min(max(0, x), max(0, w - actor.width())) for x, actor in zip(xs, self.actors)]
        bottom = 102
        if not self.install_here.isHidden():
            bottom += self.install_here.sizeHint().height() + 16
        return [QPoint(x, h - actor.height() - bottom) for x, actor in zip(xs, self.actors)]

    def fit_to_viewport(self, width, height):
        super().fit_to_viewport(width, height)
        if width < 650 or height < (580 if not self.install_here.isHidden() else 450) or self.actions.direction() == QBoxLayout.Direction.TopToBottom:
            for actor in self.actors:
                actor.hide()
        elif self.isVisible():
            for actor, spot in zip(self.actors, self.actor_spots()):
                actor.place(spot)
                actor.show()

    def check_live(self, size):
        self.live_ready = False
        self.install_here.hide()
        if not WINDOWS or self.win.args.demo:
            return
        from furros_dl_boot_ui import BootWorker
        import furros_dl_live as live
        if not live.pinned(size) or self.live_check is not None:
            return
        self.live_check = BootWorker(self, live.supported, size)
        self.live_check.finished.connect(self.live_checked)
        self.live_check.start()

    def live_checked(self):
        check, self.live_check = self.live_check, None
        self.live_ready = check.result is True
        check.deleteLater()
        if self.win.current is self:
            self.update_live()

    def update_live(self):
        import furros_dl_live as live
        ready = (WINDOWS and not self.windows_written and not self.win.args.demo and self.live_ready
                 and live.recognized(self.win.iso_sha256) and bool(self.win.iso))
        self.install_here.setVisible(ready)
        for actor, spot in zip(self.actors, self.actor_spots()):
            actor.place(spot)
        if ready:
            self.next_steps.setText(T("Запусти Live на этом ПК или запиши образ на флешку.",
                                      "Start Live on this PC or write a USB stick."))
            self.win.page_frames["done"].fit_contents()

    def prepare_live(self):
        import furros_dl_live as live
        if (not self.install_here.isVisible() or not self.live_ready
                or not live.recognized(self.win.iso_sha256) or self.windows_written or self.win.current is not self):
            return
        if "live" not in self.win.pages:
            self.win.set_page("live", LivePage(self.win))
        self.win.show_page("live")

    def open_boot_guide(self):
        if not self.windows_written or self.boot.isHidden():
            return
        from furros_dl_boot_ui import BootGuide

        guide = BootGuide(self, LANG, allow_power=not self.win.args.demo)
        guide.exec()
        guide.deleteLater()

    def enter(self, written=False):
        self.path.setText(self.win.iso or "")
        self.usb.setVisible(not written and (LINUX or WINDOWS) and bool(self.win.iso_sha256))
        self.windows_written = written and WINDOWS
        self.boot.setVisible(self.windows_written)
        self.open.setVisible(not self.windows_written)
        if written:
            self.title.setText(T("Флешка готова! 🎉", "The stick is ready! 🎉"))
            self.next_steps.setText(T("Вставь её в компьютер и выбери в меню загрузки (F8 / F11 / F12 / Esc).",
                                      "Plug it in and pick it in the boot menu (F8 / F11 / F12 / Esc)."))
            if self.windows_written:
                self.next_steps.setText(T("Открой инструкцию перед перезагрузкой.",
                                          "Open the guide before restarting."))
            self.usb.hide()
        else:
            self.title.setText(T("Образ готов!", "The image is ready!"))
            self.next_steps.setText(T("Для установки подключи флешку и нажми «Записать на флешку».",
                                      "To install, plug in a USB stick and select Write to a USB stick.")
                                    if self.usb.isVisible() else "")
        self.update_live()
        if (self.width() >= 660 and self.height() >= (580 if not self.install_here.isHidden() else 450)
                           and self.actions.direction() == QBoxLayout.Direction.LeftToRight):
            for i, (a, spot) in enumerate(zip(self.actors, self.actor_spots())):
                a.slide_in(QPoint(spot.x(), self.height() + 10), spot, delay=200 + i * 220)
                QTimer.singleShot(1300 + i * 260, a, a.hop)
                QTimer.singleShot(2600 + i * 260, a, a.hop)
        QTimer.singleShot(400, self, self.confetti.burst)
        QTimer.singleShot(1400, self, lambda: self.confetti.burst(60))


class UsbPage(Page):
    """Select a USB device and explicitly confirm erasing it."""

    def __init__(self, win):
        super().__init__(win)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 44, 56, 30)
        outer.addWidget(label(T("Запись на флешку", "Write to a USB stick"), "title"))
        outer.addWidget(label(T("Здесь только USB-диски — внутренние диски компьютера сюда не попадают.",
                                "Only USB disks are shown here — the computer's internal disks never are."), "dim"))
        outer.addSpacing(12)
        body = QHBoxLayout()
        body.setSpacing(28)
        controls = QVBoxLayout()
        body.addLayout(controls, 1)
        self.lapa = Actor("lapa-grr.png", 200, self)
        body.addWidget(self.lapa, 0, Qt.AlignTop)
        outer.addLayout(body, 1)
        self.list = QVBoxLayout()
        controls.addLayout(self.list)
        self.buttons = []
        self.refresh = QPushButton(T("Обновить список", "Refresh"))
        self.refresh.clicked.connect(self.fill)
        controls.addWidget(self.refresh, 0, Qt.AlignLeft)
        self.status = label("", "dim")
        self.status.setTextFormat(Qt.PlainText)
        controls.addWidget(self.status)
        self.diagnostic = ""
        self.copy = QPushButton(T("Скопировать диагностику", "Copy diagnostics"))
        self.copy.clicked.connect(self.copy_diagnostic)
        controls.addWidget(self.copy, 0, Qt.AlignLeft)
        self.scan_status = label("", "dim")
        controls.addWidget(self.scan_status)
        self.capacity = label("", "dim")
        controls.addWidget(self.capacity)
        controls.addSpacing(12)
        self.consent_text = T("Я понимаю, что ВСЁ на выбранной флешке будет удалено",
                              "I understand that EVERYTHING on the chosen stick will be erased")
        self.sure = QCheckBox(self.consent_text)
        self.sure.setAccessibleName(self.consent_text)
        self.sure.toggled.connect(self.sync)
        controls.addWidget(self.sure)
        controls.addStretch()
        row = QHBoxLayout()
        back = QPushButton(T("Назад", "Back"))
        back.clicked.connect(lambda: self.win.show_page("done"))
        self.go = QPushButton(T("Записать", "Write"))
        self.go.setObjectName("go")
        self.go.clicked.connect(self.write)
        row.addWidget(back)
        row.addStretch()
        row.addWidget(self.go)
        outer.addLayout(row)
        self.adapt_row(row)
        self.chosen = None
        self.scan = None

    def fit_to_viewport(self, width, height):
        super().fit_to_viewport(width, height)
        from furros_dl_layout import wrap_control_text

        if height < 500:
            self.layout().setContentsMargins(20, 10, 20, 12)
        art = width >= 820 and height >= 450
        self.lapa.setVisible(art)
        margins = self.layout().contentsMargins()
        text_width = width - margins.left() - margins.right() - 35 - (self.lapa.width() + 28 if art else 0)
        self.sure.setText(wrap_control_text(self.sure, self.consent_text, max(120, text_width)))

    def enter(self, error="", diagnostic=""):
        self.status.setText(error)
        self.status.setVisible(bool(error))
        self.diagnostic = diagnostic
        self.copy.setText(T("Скопировать диагностику", "Copy diagnostics"))
        self.copy.setVisible(bool(diagnostic))
        self.sure.setChecked(False)
        self.fill()
        self.lapa.shake()

    def copy_diagnostic(self):
        QApplication.clipboard().setText(self.diagnostic)
        self.copy.setText(T("Диагностика скопирована", "Diagnostics copied"))

    def fill(self):
        if self.scan and self.scan.isRunning():
            return
        for b in self.buttons:
            self.list.removeWidget(b)
            b.hide()
            b.deleteLater()
        self.buttons, self.chosen = [], None
        self.scan_status.clear()
        self.scan_status.hide()
        self.sure.setChecked(False)
        self.sync()
        self.refresh.setEnabled(False)
        self.scan = UsbScanWorker(self)
        self.scan.found.connect(self.show_disks)
        self.scan.failed.connect(self.scan_failed)
        self.scan.finished.connect(lambda: self.refresh.setEnabled(True))
        self.scan.start()

    def scan_failed(self, ru, en):
        self.scan_status.setText(T(ru, en))
        self.scan_status.show()

    def show_disks(self, disks):
        if not disks:
            b = label(T("Флешка не найдена — вставь её и нажми «Обновить список».",
                        "No stick found — plug it in and press Refresh."), "dim")
            self.list.addWidget(b)
            self.buttons.append(b)
        for d in disks:
            b = QPushButton(f"{(d.get('model') or 'USB').strip()} — {core.human(int(d['size']), RU)}  ({d['path']})")
            b.setCheckable(True)
            b.clicked.connect(lambda _=False, d=d, b=b: self.pick(d, b))
            self.list.addWidget(b)
            self.buttons.append(b)
        self.sync()
        # A USB scan can finish after the page was laid out, especially under TCG.
        self.win.page_frames["usb"].fit_contents()
        self.layout().activate()
        self.updateGeometry()

    def pick(self, d, btn):
        if d != self.chosen:
            self.sure.setChecked(False)
        for b in self.buttons:
            if isinstance(b, QPushButton):
                b.setChecked(b is btn)
        self.chosen = d
        self.sync()

    def sync(self):
        try:
            size = os.path.getsize(self.win.iso) if self.chosen else 0
        except OSError:
            size = 0
        warning = ""
        if self.chosen and not core.usb_sector_supported(self.chosen):
            warning = T(*core.USB_SECTOR_ERROR)
        elif size and int(self.chosen["size"]) < size:
            warning = T("На флешке недостаточно места для ISO", "The USB stick is too small for this ISO")
        self.capacity.setText(warning)
        self.capacity.setVisible(bool(warning))
        self.sure.setEnabled(bool(size) and not warning)
        self.go.setEnabled(self.sure.isEnabled() and self.sure.isChecked())

    def write(self):
        if self.go.isEnabled():
            self.win.start_write(self.chosen)


class ErrorPage(Page):
    def __init__(self, win):
        super().__init__(win)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 60, 56, 30)
        outer.addWidget(label(T("Грр, что-то пошло не так", "Grr, something went wrong"), "title"))
        self.msg = label("", "stage")
        self.msg.setTextFormat(Qt.PlainText)
        outer.addWidget(self.msg)
        # private test builds: GitHub only lets collaborators in with a personal token (classic, "repo" scope)
        self.token_box = QWidget(self)
        tb = QVBoxLayout(self.token_box)
        tb.setContentsMargins(0, 18, 0, 0)
        tb.addWidget(label(T("Закрытая сборка для тестеров: вставь свой токен GitHub. Создать его: github.com → "
                             "Settings → Developer settings → Personal access tokens → Tokens (classic) → "
                             "Generate new token, отметь «repo», срок — 7 дней. Токен не сохраняется.",
                             "Private test build: paste your GitHub token. To make one: github.com → Settings → "
                             "Developer settings → Personal access tokens → Tokens (classic) → Generate new token, "
                             "tick “repo”, expiry 7 days. The token is not saved."), "dim"))
        self.token = QLineEdit(self.token_box)
        self.token.setEchoMode(QLineEdit.Password)
        self.token.setPlaceholderText("ghp_…")
        self.token.setMaximumWidth(520)
        tb.addWidget(self.token)
        outer.addWidget(self.token_box)
        self.token_box.setVisible(False)
        if WINDOWS and not self.win.args.demo:
            from furros_dl_repair_ui import add_repair
            add_repair(self, outer, LANG, T)
        outer.addStretch()
        row = QHBoxLayout()
        again = QPushButton(T("Попробовать снова", "Try again"))
        again.setObjectName("go")
        again.clicked.connect(self.retry)
        close = QPushButton(T("Закрыть", "Close"))
        close.clicked.connect(self.win.close)
        row.addWidget(again)
        self.diagnostic = ""
        self.copy = QPushButton(T("Скопировать диагностику", "Copy diagnostics"))
        self.copy.clicked.connect(self.copy_diagnostic)
        row.addWidget(self.copy)
        row.addWidget(close)
        row.addStretch()
        outer.addLayout(row)
        self.adapt_row(row)
        self.lapa = Actor("lapa-grr.png", 280, self)
        self.lapa.lower()

    def resizeEvent(self, _):
        self.lapa.setVisible(self.width() >= 820 and self.height() >= 520 and self.token_box.isHidden())
        self.lapa.move(self.width() - self.lapa.width() - 60, self.height() - self.lapa.height() - 94)

    def retry(self):
        if self.token_box.isVisible() and self.token.text().strip():
            self.win.token = self.token.text().strip()
            self.win.build = None
        self.win.show_page("setup")

    def copy_diagnostic(self):
        QApplication.clipboard().setText(self.diagnostic)
        self.copy.setText(T("Диагностика скопирована", "Diagnostics copied"))

    def enter(self, ru="", en="", need_token=False, diagnostic=""):
        self.msg.setText(T(ru, en))
        self.diagnostic = diagnostic or self.win.diagnostics(en, stage="release")
        self.copy.setText(T("Скопировать диагностику", "Copy diagnostics"))
        self.token_box.setVisible(need_token)
        self.lapa.setVisible(self.width() >= 820 and self.height() >= 520 and not need_token)
        QTimer.singleShot(300, self, self.lapa.shake)


class LangPage(Page):
    """First screen: Lapa waves, five big language buttons. The system language is highlighted."""

    def __init__(self, win):
        super().__init__(win)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(56, 70, 56, 40)
        brand = QHBoxLayout()
        logo = QLabel()
        logo.setPixmap(pix("paw.png").scaledToHeight(40, Qt.SmoothTransformation))
        brand.addWidget(logo)
        brand.addWidget(label("FurrOS", "title"), 1)
        outer.addLayout(brand)
        outer.addWidget(label(I18N.TITLE, "dim"))
        self.gap = QSpacerItem(0, 30)
        outer.addItem(self.gap)
        self.languages = []
        for code, name in I18N.LANGS:
            b = QPushButton(name)
            b.setObjectName("go" if code == LANG else "")
            b.setMinimumWidth(320)
            self.languages.append(b)
            b.setCursor(Qt.PointingHandCursor)
            b.setStyleSheet("font-size: 20px; padding: 12px 30px; text-align: left;")
            if code != LANG:
                hard_shadow(b, 4)
            b.clicked.connect(lambda _=False, c=code: self.win.choose_lang(c))
            outer.addWidget(b, 0, Qt.AlignLeft)
            if code == LANG:
                glow(b)
        outer.addStretch()
        self.lapa = Actor("lapa-wave-ny.png", 360, self)

    def fit_to_viewport(self, width, height):
        super().fit_to_viewport(width, height)
        short = height < 510
        if short:
            self.layout().setContentsMargins(20, 10, 20, 12)
        self.gap.changeSize(0, 8 if short else 30)
        for button in self.languages:
            button.setMinimumWidth(min(320, max(120, width - 48)))
        self.layout().invalidate()

    def space_for_lapa(self):
        return self.width() >= self.layout().contentsMargins().left() + 320 + self.lapa.width() + 90

    def resizeEvent(self, _):
        self.lapa.setVisible(self.space_for_lapa())
        self.lapa.move(self.width() - self.lapa.width() - 70, self.height() - self.lapa.height() - 20)

    def enter(self):
        if self.space_for_lapa():
            self.lapa.slide_in(QPoint(self.width() + 20, self.height() - self.lapa.height() - 20),
                               QPoint(self.width() - self.lapa.width() - 70, self.height() - self.lapa.height() - 20))
            QTimer.singleShot(900, self, self.lapa.hop)


# ------------------------------------------------------------------ window

class Window(QWidget):
    def __init__(self, args):
        super().__init__()
        self.args = args
        self.settings = QSettings("FurrOS", "Downloader-Rust" if args.preview else "Downloader")
        self.resume_on_open = (not args.demo and self.settings.value("resumeDownload", False, type=bool)
                               and self.settings.value("resumeRepository", "", type=str) == args.repo)
        self.channel = None
        if getattr(args, "combined", False):
            from furros_dl_preview import bundled_channels, preview_tag
            saved_tag = self.settings.value("resumeTag", "", type=str) if self.resume_on_open else ""
            channels = bundled_channels()
            self.channel = next((name for name, version in channels.items() if preview_tag(version) == saved_tag),
                                next(iter(channels)))
        self.token = None if args.preview else os.environ.get("GITHUB_TOKEN")
        self.build = None
        self.folder = "."
        self.iso = None
        self.iso_sha256 = None
        self.usb_writing = False
        self.worker = None
        self._finder = None
        self.compatibility_dialog = None
        self.close_timer = QTimer(self, interval=100, timeout=self.close)
        self.setWindowTitle("FurrOS Downloader")
        self.setWindowIcon(QIcon(str(ASSETS / "paw.png")))
        self.resize(1000, 660)
        self.backdrop = Backdrop(self)
        self.stack = QStackedLayout()
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        holder = QWidget(self)
        holder.setLayout(self.stack)
        root.addWidget(holder)
        self.pages = {}
        self.page_frames = {}
        self.set_page("lang", LangPage(self))
        self.work_screen = None
        self.center_on_show = True
        self.backdrop.lower()
        self.current = None
        if args.lang:
            QTimer.singleShot(150, self, lambda: self.choose_lang(args.lang))
        else:
            QTimer.singleShot(150, self, lambda: self.show_page("lang"))

    def choose_lang(self, code):
        global LANG, RU
        LANG, RU = code, code == "ru"
        for name, cls in (("intro", IntroPage), ("setup", SetupPage), ("download", DownloadPage), ("done", DonePage),
                          ("usb", UsbPage), ("error", ErrorPage)):
            self.set_page(name, cls(self))
        self.show_page("setup" if self.args.no_intro else "intro")

    def set_page(self, name, page):
        if name in self.page_frames:
            old = self.page_frames.pop(name)
            self.stack.removeWidget(old)
            old.deleteLater()
        self.pages[name] = page
        from furros_dl_layout import PageScrollArea

        frame = PageScrollArea(page)
        self.page_frames[name] = frame
        self.stack.addWidget(frame)

    def showEvent(self, event):
        super().showEvent(event)
        QTimer.singleShot(0, self, self.watch_work_area)

    def event(self, event):
        handled = super().event(event)
        if (event.type() in (QEvent.Type.ScreenChangeInternal, QEvent.Type.DevicePixelRatioChange)
                and self.isVisible()):
            QTimer.singleShot(0, self, self.watch_work_area)
        return handled

    def watch_work_area(self):
        screen = self.screen()
        if screen is not self.work_screen:
            if self.work_screen is not None:
                self.work_screen.availableGeometryChanged.disconnect(self.queue_fit_to_screen)
            self.work_screen = screen
            if screen is not None:
                screen.availableGeometryChanged.connect(self.queue_fit_to_screen)
        self.fit_to_screen()
        QTimer.singleShot(100, self, self.fit_to_screen)

    def queue_fit_to_screen(self, *_):
        QTimer.singleShot(0, self, self.fit_to_screen)

    def fit_to_screen(self):
        from furros_dl_layout import fit_work_area

        fit_work_area(self, center=self.center_on_show)
        self.center_on_show = False

    def resizeEvent(self, _):
        self.backdrop.setGeometry(self.rect())

    def show_page(self, name, *a):
        if self.close_timer.isActive():
            return
        page = self.pages[name]
        if self.current and hasattr(self.current, "leave"):
            self.current.leave()
        frame = self.page_frames[name]
        self.stack.setCurrentWidget(frame)
        frame.fit_contents()
        frame.reset_scroll()
        self.current = page
        eff = QGraphicsOpacityEffect(page)
        page.setGraphicsEffect(eff)
        fade = QPropertyAnimation(eff, b"opacity", page, duration=380, startValue=0.0, endValue=1.0)
        fade.finished.connect(lambda: page.setGraphicsEffect(None))
        fade.start(QPropertyAnimation.DeleteWhenStopped)
        page.setFocus()
        page.enter(*a)
        frame.fit_contents()

    def find_build(self):
        if self.args.demo:
            QTimer.singleShot(900, self, lambda: self._found(DemoBuild()))
            return
        if self._finder is not None:
            return
        self._finder = FindWorker(self.args.repo, self.args.tag, self.token, self.args.preview, self.channel)
        self._finder.found.connect(self._found)
        if self.channel:
            setup = self.pages["setup"]
            setup.loading_channel()
            setup.retry_release.setEnabled(False)
            self._finder.failed.connect(setup.channel_failed)
        else:
            self._finder.failed.connect(lambda ru, en, need: self.show_page("error", ru, en, need))
        self._finder.finished.connect(self.find_finished)
        self._finder.start()

    def find_finished(self):
        self._finder.deleteLater()
        self._finder = None
        if self.channel:
            setup = self.pages["setup"]
            setup.channels.setEnabled(True)
            setup.retry_release.setEnabled(True)
            self.page_frames["setup"].fit_contents()

    def _found(self, b):
        if self.resume_on_open and self.settings.value("resumeTag", "", type=str) != b.tag:
            self.resume_on_open = False
        self.ubuntu_build = getattr(b, "ubuntu", None) if self.args.sha256 is None else None
        if b.has_offline and self.args.sha256 is None and not getattr(b, "offline_only", False):
            b = b.select_variant(self.settings.value("offline", True, type=bool))
        self.arch_build = b
        default_base = "arch" if self.ubuntu_build is None or getattr(self, "channel", None) == "stable" else "ubuntu"
        base = self.settings.value("resumeBase", "arch", type=str) if self.resume_on_open else default_base
        if base == "ubuntu" and self.ubuntu_build is None:
            self.resume_on_open = False
        self.build = self.ubuntu_build if base == "ubuntu" and self.ubuntu_build else b
        if self.current is self.pages["setup"]:
            self.pages["setup"].show_build(self.build)

    def start_job(self, local_iso=None):
        build, folder = self.build, self.folder
        if self.args.demo:
            factory = lambda pr, nt: DemoJob(build, folder, pr, nt)  # noqa: E731
        else:
            factory = lambda pr, nt: core.Job(build, folder, pr, nt,  # noqa: E731
                                              expected_sha256=self.args.sha256, local_iso=local_iso)
        self.pages["done"].check_live(build.size)
        self.show_page("download", build)
        self.worker = JobWorker(factory)
        page = self.pages["download"]
        self.worker.progress.connect(page.on_progress)
        self.worker.note.connect(page.on_note)
        self.worker.done.connect(self._job_done)
        self.worker.failed.connect(lambda ru, en: self.show_page("error", ru, en, False,
                                                                 self.diagnostics(en, stage="download", worker=self.worker)))
        self.worker.start()

    def stop_job(self):
        if self.worker:
            self.worker.stop()

    def open_compatibility(self, size):
        from furros_dl_nousb_ui import NoUsbDialog

        if self.compatibility_dialog is not None:
            self.compatibility_dialog.update_size(size)
            self.compatibility_dialog.raise_()
            self.compatibility_dialog.activateWindow()
            return
        dialog = self.compatibility_dialog = NoUsbDialog(self, LANG, size)

        def closed():
            self.compatibility_dialog = None
            dialog.deleteLater()

        dialog.finished.connect(closed)
        dialog.show()

    def _job_done(self, iso):
        if not self.args.demo:
            self.settings.setValue("resumeDownload", False)
        self.iso = iso
        self.iso_sha256 = getattr(self.worker.job, "verified_sha256", None)
        self.show_page("done")

    def start_write(self, disk):
        if not self.iso_sha256 or self.usb_writing:
            return
        iso = self.iso
        expected_sha256 = self.iso_sha256

        def factory(pr, nt):
            class W:
                def stop(self):
                    pass

                def run(self):
                    core.write_usb(iso, disk, pr, root_cmd=("pkexec",), expected_sha256=expected_sha256)
                    return iso
            return W()
        self.usb_writing = True
        self.show_page("download")
        page = self.pages["download"]
        page.set_mode("prepare-usb")
        page.stop.setEnabled(False)
        self.worker = JobWorker(factory)
        self.worker.progress.connect(page.on_progress)
        self.worker.done.connect(lambda _: self.finish_write())
        self.worker.failed.connect(lambda ru, en: self.finish_write(T(ru, en),
                                                                    self.diagnostics(en, stage="prepare-usb", worker=self.worker, disk=disk)))
        self.worker.start()

    def diagnostics(self, message, *, stage, worker=None, disk=None):
        tag = getattr(self.build, "tag", None) or self.args.tag or "automatic"
        version = downloader_build(getattr(self.args, "combined", False))
        lines = [f"FurrOS Downloader {version}", f"System: {sys.platform}", f"Release: {tag}"]
        if worker and worker.last_progress:
            stage, done, total = worker.last_progress
            lines.append(f"Progress: {done}/{total} bytes")
        lines.append(f"Stage: {stage}")
        if disk:
            lines.append(f"USB: {(disk.get('model') or 'USB').strip()} ({disk['size']} bytes)")
        lines.append(message)
        return "\n".join(lines)

    def finish_write(self, error=None, diagnostic=""):
        self.usb_writing = False
        if error is not None:
            self.show_page("usb", error, diagnostic)
        else:
            self.show_page("done", True)

    def closeEvent(self, e):
        if self.usb_writing or getattr(self, "repair_busy", False) or getattr(self, "live_busy", False):
            e.ignore()
            return
        setup = self.pages.get("setup")
        if getattr(setup, "update_worker", None) and setup.update_worker.isRunning():
            e.ignore()
            return
        usb_page = self.pages.get("usb")
        if setup:
            setup.leave()
        if self.worker and self.worker.isRunning():
            self.worker.stop()
        if self.compatibility_dialog is not None:
            self.compatibility_dialog.reject()
        compatibility_worker = self.compatibility_dialog.worker if self.compatibility_dialog else None
        threads = (self.worker, self._finder, compatibility_worker, getattr(self.pages.get("done"), "live_check", None),
                   setup.scan if setup else None, usb_page.scan if usb_page else None)
        if any(thread and thread.isRunning() for thread in threads):
            if not self.close_timer.isActive():
                self.setWindowTitle(T("FurrOS Downloader · Останавливаюсь…", "FurrOS Downloader · Stopping…"))
                self.setEnabled(False)
                self.close_timer.start()
            e.ignore()
            return
        self.close_timer.stop()
        e.accept()


def main(preview=False, combined=False):
    global LANG, RU
    if WINDOWS and len(sys.argv) == 2 and sys.argv[1] in ("--finish-paging", "--cancel-paging"):
        from furros_dl_live import worker
        sys.exit(worker(None, None, resume=True, cancel=sys.argv[1] == "--cancel-paging"))
    if WINDOWS and len(sys.argv) == 4:
        import furros_dl_live as live
        if sys.argv[1] in live.INLINE:
            sys.exit(live.worker(sys.argv[2], sys.argv[3], action=sys.argv[1]))
    if WINDOWS and len(sys.argv) == 4 and sys.argv[1] == "--prepare-live":
        from furros_dl_live import worker
        sys.exit(worker(sys.argv[2], sys.argv[3]))
    if WINDOWS and len(sys.argv) == 3 and sys.argv[1] == "--repair-furrboot":
        from furros_dl_repair import worker
        sys.exit(worker(sys.argv[2]))
    ap = argparse.ArgumentParser()
    ap.add_argument("--resume-live", action="store_true", help=argparse.SUPPRESS)
    try:
        import furros_dl_build  # written by the testers' build script: REPO = "owner/name"
        default_repo = furros_dl_build.REPO
    except ImportError:
        default_repo = core.REPO
    ap.add_argument("--repo", default=default_repo)
    ap.add_argument("--sha256", help="expected ISO SHA-256 from an independently trusted source")
    ap.add_argument("--tag")
    ap.add_argument("--demo", action="store_true", help="the whole show without downloading anything")
    ap.add_argument("--no-intro", action="store_true")
    ap.add_argument("--lang", choices=[c for c, _ in I18N.LANGS])
    args = ap.parse_args()
    args.preview = preview
    args.combined = WINDOWS and combined and not args.demo
    if preview and (args.repo != core.REPO or args.tag or args.sha256):
        ap.error("Preview channel is fixed to main")
    if args.combined and (args.repo != core.REPO or args.tag or args.sha256):
        ap.error("The Stable and Preview channels use fixed public releases")
    app = QApplication(sys.argv)
    from PySide6.QtCore import QLocale
    LANG = QLocale.system().name()[:2] if QLocale.system().name()[:2] in dict(I18N.LANGS) else "en"
    RU = LANG == "ru"
    QFontDatabase.addApplicationFont(str(ASSETS / "Nunito.ttf"))
    app.setFont(QFont("Nunito", 11))
    apply_theme(app)
    if WINDOWS and getattr(sys, "frozen", False) and not args.demo:
        import furros_dl_paging as paging
        if args.resume_live or paging.pending():
            paging.resume_dialog(app, RU)
            return
    w = Window(args)
    if preview:
        w.setWindowTitle("FurrOS Downloader · FurrOS Beta")
    w.show()
    sys.exit(app.exec())


def public_entry(combined=False):
    if WINDOWS and len(sys.argv) == 6 and sys.argv[1] == "--usb-worker":
        from furros_dl_winusb import worker_main
        sys.exit(worker_main(*sys.argv[2:]))
    main(combined=combined)


if __name__ == "__main__":
    public_entry()
