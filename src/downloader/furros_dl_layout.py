"""Keep the Windows wizard inside the native work area at any DPI."""

from PySide6.QtCore import QEvent, QTimer
from PySide6.QtWidgets import QDialog, QFrame, QScrollArea


def fit_work_area(widget, preferred=None, *, center=False):
    """Fit the decorated window to Qt's logical work area, including its native frame."""
    if widget.isMaximized() or widget.isFullScreen():
        return
    screen = widget.screen()
    if screen is None:
        return
    area = screen.availableGeometry()
    frame = widget.frameGeometry()
    width = max(1, area.width() - max(0, frame.width() - widget.width()))
    height = max(1, area.height() - max(0, frame.height() - widget.height()))
    widget.setMinimumSize(min(350, width), min(270, height))
    preferred = preferred or widget.size()
    widget.resize(min(preferred.width(), width), min(preferred.height(), height))
    window = widget.frameGeometry()
    if center:
        window.moveCenter(area.center())
    x = max(area.left(), min(window.left(), area.right() - window.width() + 1))
    y = max(area.top(), min(window.top(), area.bottom() - window.height() + 1))
    if widget.pos().x() != x or widget.pos().y() != y:
        widget.move(x, y)


class WorkAreaDialog(QDialog):
    def size_for_screen(self, width=750, height=660):
        area = self.screen().availableGeometry()
        safe_width = max(1, area.width() - 48)
        safe_height = max(1, area.height() - 60)
        self.setMinimumSize(min(350, safe_width), min(270, safe_height))
        self.resize(min(width, safe_width), min(height, safe_height))

    def showEvent(self, event):
        super().showEvent(event)
        QTimer.singleShot(0, self, self.fit_screen)

    def event(self, event):
        handled = super().event(event)
        if self.isVisible() and event.type() in (QEvent.Type.ScreenChangeInternal, QEvent.Type.DevicePixelRatioChange):
            QTimer.singleShot(0, self, self.fit_screen)
        return handled

    def fit_screen(self):
        fit_work_area(self)


class PageScrollArea(QScrollArea):
    """Scroll the content of one page without imposing its size on the window."""
    def __init__(self, page):
        super().__init__()
        self.setFrameShape(QFrame.Shape.NoFrame)
        self.setObjectName("wizardScroll")
        self.setWidgetResizable(True)
        self.viewport().setObjectName("wizardViewport")
        self.setStyleSheet("""
            QScrollArea#wizardScroll, QWidget#wizardViewport { background: transparent; }
            QScrollBar:vertical { width: 10px; background: #1E1218; border-radius: 5px; }
            QScrollBar::handle:vertical { background: #835667; border-radius: 5px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        """)
        self.setWidget(page)
        self.viewport().setAutoFillBackground(False)
        page.setAutoFillBackground(False)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self.fit_contents()

    def fit_contents(self):
        page = self.widget()
        if page is not None:
            viewport = self.viewport().size()
            # Preserve the width of controls when a vertical bar appears.
            page.fit_to_viewport(max(1, viewport.width() - 10), viewport.height())

    def reset_scroll(self):
        self.horizontalScrollBar().setValue(0)
        self.verticalScrollBar().setValue(0)


def wrap_control_text(control, text, width):
    """Place explicit line breaks at word boundaries for a compact checkbox."""
    pixels = control.fontMetrics()
    lines = []
    line = ""
    for word in text.split():
        trial = f"{line} {word}" if line else word
        if line and pixels.horizontalAdvance(trial) > width:
            lines.append(line)
            line = word
        else:
            line = trial
    if line:
        lines.append(line)
    return "\n".join(lines)
