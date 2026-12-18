"""An offline page for selecting and checking the ISO built for this QA executable."""

from pathlib import Path

from PySide6.QtCore import QLocale, Qt
from PySide6.QtGui import QFont, QFontDatabase
from PySide6.QtWidgets import QApplication, QFileDialog, QPushButton, QVBoxLayout

import furros_downloader_gui as gui
from furros_dl_localqa import LocalCheck


TEXT = {
    "title": ("Проверка локального ISO", "Verify a local ISO", "Sprawdź lokalny obraz ISO", "Verificar un ISO local",
        "Lokale ISO-Datei prüfen"),
    "hint": ("Выбери указанный образ FurrOS. После проверки выбери флешку или запуск Live на совместимом ПК.",
             "Select the named FurrOS image. After verification choose USB or start Live on a supported PC.",
             "Wybierz wskazany obraz FurrOS na dysku. Kreator go sprawdzi, a potem umożliwi zapis na pendrive.",
             "Selecciona la imagen de FurrOS indicada en tu disco. El asistente la verifica antes de ofrecer grabarla en el USB.",
        "Wähle das angegebene FurrOS-Abbild aus. Nach der Prüfung kannst du einen USB-Stick erstellen oder das Live-System auf einem unterstützten PC starten."),
    "check": ("Проверяю локальный ISO", "Verifying the local ISO", "Sprawdzam lokalny obraz ISO", "Verificando el ISO local",
        "Lokale ISO-Datei wird geprüft"),
    "choose": ("Выбрать локальный ISO…", "Choose a local ISO…", "Wybierz lokalny obraz ISO…", "Elegir un ISO local…",
        "Lokale ISO-Datei auswählen…"),
    "opener": ("Выбери тестовый ISO FurrOS", "Choose the FurrOS test ISO", "Wybierz testowy obraz FurrOS", "Elige el ISO de prueba de FurrOS",
        "FurrOS-Test-ISO auswählen"),
    "verified": ("ISO проверен", "ISO verified", "Obraz ISO sprawdzony", "ISO verificado",
        "ISO-Datei geprüft"),
    "write_verified": ("Флешка готова", "The USB stick is ready", "Pendrive jest gotowy", "El USB está listo",
        "Der USB-Stick ist bereit"),
    "retry": ("Выбери ISO, указанный выше, и повтори проверку.",
              "Select the ISO named above and try again.",
              "Wybierz wskazany obraz ISO i spróbuj ponownie.",
              "Selecciona el ISO indicado arriba e inténtalo otra vez.",
        "Wähle die oben genannte ISO-Datei und versuche es erneut."),
}
LANG_INDEX = {"ru": 0, "en": 1, "pl": 2, "es": 3, "de": 4}


def t(key):
    return TEXT[key][LANG_INDEX.get(gui.LANG, 1)]


class LocalSelectPage(gui.Page):
    def __init__(self, win):
        super().__init__(win)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(56, 44, 56, 30)
        layout.addWidget(gui.label(t("title"), "title"))
        layout.addWidget(gui.label(t("hint"), "dim"))
        details = gui.label(win.identity.name + "\n" + gui.core.human(win.identity.size, gui.RU), "stage")
        details.setTextFormat(Qt.TextFormat.PlainText)
        details.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        layout.addSpacing(20)
        layout.addWidget(details)
        self.error = gui.label("", "dim")
        self.error.setTextFormat(Qt.TextFormat.PlainText)
        layout.addWidget(self.error)
        self.pick = QPushButton(t("choose"))
        self.pick.setObjectName("go")
        self.pick.clicked.connect(self.choose_iso)
        layout.addWidget(self.pick, 0, Qt.AlignmentFlag.AlignLeft)
        layout.addStretch()

    def enter(self, message=""):
        self.error.setText(message)

    def choose_iso(self):
        path, _ = QFileDialog.getOpenFileName(self, t("opener"), str(Path.home()), f"ISO ({self.win.identity.name})")
        if path:
            self.win.check_iso(path)


class LocalProgressPage(gui.DownloadPage):
    def enter(self, build=None):
        super().enter(build)
        self.tip_timer.stop()
        self.stage.setText(t("check"))
        self.info.clear()

    def next_tip(self):
        pass

    def set_mode(self, stage):
        super().set_mode(stage)
        if stage == "check" and not self.win.usb_writing:
            self.stage.setText(t("check"))


class LocalDonePage(gui.DonePage):
    def enter(self, written=False):
        super().enter(written)
        self.title.setText(t("write_verified" if written else "verified"))


class LocalWindow(gui.Window):
    def __init__(self, args, identity):
        self.identity = identity
        super().__init__(args)
        self.setWindowTitle("FurrOS Downloader · Local QA")

    def choose_lang(self, code):
        gui.LANG, gui.RU = code, code == "ru"
        for name, cls in (("local", LocalSelectPage), ("download", LocalProgressPage),
                          ("done", LocalDonePage), ("usb", gui.UsbPage)):
            self.set_page(name, cls(self))
        self.show_page("local")

    def find_build(self):
        raise RuntimeError("The Local QA channel does not look up downloads")

    def start_job(self, local_iso=None):
        if local_iso is not None:
            self.check_iso(local_iso)

    def check_iso(self, path):
        if self.worker and self.worker.isRunning():
            return
        self.iso = self.iso_sha256 = None
        self.pages["done"].check_live(self.identity.size)
        self.show_page("download")
        self.worker = gui.JobWorker(lambda progress, _note: LocalCheck(self.identity, path, progress))
        self.worker.progress.connect(self.pages["download"].on_progress)
        self.worker.done.connect(self.local_verified)
        self.worker.failed.connect(self.local_failed)
        self.worker.start()

    def local_verified(self, path):
        if self.worker.job.verified_sha256 != self.identity.sha256:
            self.local_failed("", "")
            return
        self.iso = path
        self.iso_sha256 = self.identity.sha256
        self.folder = str(Path(path).parent)
        self.show_page("done")

    def local_failed(self, ru, en):
        self.show_page("local", " ".join(s for s in (gui.T(ru, en), t("retry")) if s))


def run(identity, args):
    app = QApplication(["FurrOS Downloader · Local QA"])
    gui.LANG = QLocale.system().name()[:2]
    if gui.LANG not in LANG_INDEX:
        gui.LANG = "en"
    gui.RU = gui.LANG == "ru"
    QFontDatabase.addApplicationFont(str(gui.ASSETS / "Nunito.ttf"))
    app.setFont(QFont("Nunito", 11))
    app.setStyleSheet(gui.QSS)
    window = LocalWindow(args, identity)
    window.show()
    return app.exec()
