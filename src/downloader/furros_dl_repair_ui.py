"""FurrBoot repair is available independently of release discovery."""
from PySide6.QtCore import QThread, Qt
from PySide6.QtWidgets import QLabel, QMessageBox, QPushButton

import furros_dl_repair as repair


class Check(QThread):
    def __init__(self, parent, language):
        super().__init__(parent)
        self.language = language
        self.code = 1

    def run(self):
        try:
            self.code = repair.launch(self.language)
        except OSError:
            self.code = 1


def add_repair(page, layout, language, tr):
    hint = QLabel(repair.message("hint", language))
    hint.setObjectName("dim")
    hint.setWordWrap(True)
    layout.addWidget(hint)
    button = QPushButton(repair.message("button", language))
    layout.addWidget(button, 0, Qt.AlignLeft)
    win = page.win

    def start():
        if getattr(win, "repair_busy", False):
            return
        text = repair.message("check", language)
        if QMessageBox.question(win, "FurrBoot", text, QMessageBox.Yes | QMessageBox.No,
                                QMessageBox.No) != QMessageBox.Yes:
            return
        job = Check(win, language)

        def finish():
            win.repair_busy = False
            win.setEnabled(True)
            job.deleteLater()
            if job.code in (10, 1223):
                return
            QMessageBox.information(win, "FurrBoot", repair.message(job.code, language))

        win.repair_busy = True
        win.setEnabled(False)
        job.finished.connect(finish, Qt.QueuedConnection)
        job.start()

    button.clicked.connect(start)
