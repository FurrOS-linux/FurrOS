"""Show local artwork credits, even on Live media without a browser."""
import sys
from pathlib import Path

from PySide6.QtCore import QLocale, QUrl
from PySide6.QtGui import QDesktopServices, QIcon
from PySide6.QtWebEngineCore import QWebEnginePage
from PySide6.QtWebEngineWidgets import QWebEngineView
from PySide6.QtWidgets import QApplication


class CreditsPage(QWebEnginePage):
    def acceptNavigationRequest(self, url, kind, main):
        if main and url.scheme() in ("https", "mailto"):
            QDesktopServices.openUrl(url)
            return False
        return url.isLocalFile()


if __name__ == "__main__":
    app = QApplication(sys.argv)
    folder = Path(__file__).resolve().parent
    url = QUrl.fromLocalFile(str(folder / "artists.html"))
    lang = sys.argv[1] if len(sys.argv) > 1 else QLocale.system().name()[:2]
    url.setFragment(lang if lang in ("ru", "pl", "es", "de", "en") else "en")
    view = QWebEngineView()
    view.setPage(CreditsPage(view))
    view.setWindowIcon(QIcon(str(folder / "furros-logo.png")))
    view.titleChanged.connect(view.setWindowTitle)
    view.resize(960, 720)
    view.setUrl(url)
    view.show()
    sys.exit(app.exec())
