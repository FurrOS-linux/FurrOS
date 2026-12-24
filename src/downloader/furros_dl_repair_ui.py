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
    hint = QLabel(tr("После обновления Windows пропал выбор FurrOS? Проверь порядок загрузки UEFI.",
                     "FurrOS missing after a Windows update? Check the UEFI boot order."))
    hint.setObjectName("dim")
    hint.setWordWrap(True)
    layout.addWidget(hint)
    button = QPushButton(tr("Починить загрузчик FurrBoot", "Repair FurrBoot"))
    layout.addWidget(button, 0, Qt.AlignLeft)
    win = page.win

    def start():
        if getattr(win, "repair_busy", False):
            return
        text = tr("Мастер запросит права администратора и проверит запись и файл FurrBoot. "
                  "Если первым загружается Windows Boot Manager, мастер предложит вернуть FurrBoot на первое место. "
                  "Изменение потребует отдельного подтверждения. Сохрани ключ восстановления BitLocker, если шифрование включено.",
                  "Administrator access is required to check the FurrBoot entry and file. "
                  "If Windows Boot Manager is first, you can confirm moving FurrBoot ahead of it. "
                  "Keep your BitLocker recovery key available if encryption is enabled.")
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
            messages = {
                0: tr("FurrBoot снова первый в UEFI. Сохрани работу и перезагрузи компьютер. "
                      "Windows Boot Manager доступен через меню загрузки.",
                      "FurrBoot is first in UEFI again. Save your work and restart. "
                      "Windows Boot Manager remains available in the boot menu."),
                11: tr("FurrBoot уже первый. Если система не запускается, проверь её с Live USB.",
                       "FurrBoot is already first. If boot fails, check your installation from a live USB."),
                12: tr("Системный диск Windows зашифрован. Порядок загрузки оставлен прежним.",
                       "The Windows system drive is encrypted. The boot order was left as it was."),
                13: tr("Для этого способа нужен режим UEFI с отключённым Secure Boot. Настройки не изменены.",
                       "This method requires UEFI with Secure Boot off. No settings were changed."),
                14: tr("Не удалось подтвердить результат записи. Проверь порядок загрузки в UEFI перед повторной попыткой.",
                       "Could not verify the write. Check UEFI boot order before retrying."),
                15: tr("В порядке загрузки UEFI нет записи FurrBoot. Для восстановления записи нужен Live USB.",
                       "FurrBoot is missing from the UEFI boot order. Use a live USB to restore the entry."),
                16: tr("Файл FurrBoot не совпал с проверенной версией. Загрузка не изменена. Проверь установку с Live USB.",
                       "FurrBoot file differs from the verified version. No changes made. Check it from a live USB."),
                17: tr("Порядок загрузки изменился. Запусти проверку заново.",
                       "Boot order changed. Run the check again."),
                18: tr("Windows не смогла прочитать записи загрузки UEFI через BCD.",
                       "Windows could not read the UEFI boot entries through BCD."),
                19: tr("Текущий порядок UEFI не подходит для автоматического восстановления. Проверь его в настройках UEFI.",
                       "Automatic repair cannot use the current boot order. Check it in UEFI settings."),
                20: tr("Windows не смогла определить EFI-раздел, указанный в записи FurrBoot.",
                       "Windows could not identify the EFI partition referenced by the FurrBoot entry."),
                21: tr("В UEFI несколько записей FurrBoot. Проверь, какая из них рабочая, в меню загрузки.",
                       "UEFI has multiple FurrBoot entries. Use the boot menu to check which one works."),
                22: tr("Запись FurrBoot есть, но на указанном EFI-разделе отсутствует файл FurrBoot.",
                       "The FurrBoot entry exists, but its EFI file is missing from the referenced partition."),
                23: tr("Запись FurrBoot есть, но Windows не смогла прочитать её EFI-файл.",
                       "The FurrBoot entry exists, but Windows could not read its EFI file."),
                24: tr("Windows не смогла проверить шифрование системного диска. Порядок загрузки оставлен прежним.",
                       "Windows could not check system drive encryption. The boot order was left as it was."),
            }
            fallback = tr("Не удалось запустить или завершить проверку FurrBoot с правами администратора.",
                          "The FurrBoot check could not start or finish with administrator access.")
            QMessageBox.information(win, "FurrBoot", messages.get(job.code, fallback))

        win.repair_busy = True
        win.setEnabled(False)
        job.finished.connect(finish, Qt.QueuedConnection)
        job.start()

    button.clicked.connect(start)
