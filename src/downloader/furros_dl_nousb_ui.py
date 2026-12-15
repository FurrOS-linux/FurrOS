"""Windows UI for the read-only compatibility check."""

from html import escape

from PySide6.QtWidgets import QHBoxLayout, QLabel, QPushButton, QTextBrowser, QVBoxLayout

import furros_dl_nousb as nousb
from furros_dl_boot_ui import BootWorker
from furros_dl_layout import WorkAreaDialog


LANG_INDEX = {"ru": 0, "en": 1, "pl": 2, "es": 3}
TEXT = {
    "open": ("Проверить установку без флешки", "Check USB-free installation", "Sprawdź instalację bez pendrive’a", "Comprobar instalación sin USB"),
    "title": ("Совместимость без флешки", "Compatibility without USB", "Zgodność instalacji bez pendrive’a", "Compatibilidad sin USB"),
    "experiment": (
        "Загрузка без флешки пока доступна только на испытательном стенде. Проверка читает настройки Windows и ничего не меняет.",
        "Booting without USB is currently available only on the test bench. This check reads Windows settings and makes no changes.",
        "Rozruch bez pendrive’a jest obecnie dostępny tylko na stanowisku testowym. Sprawdzenie odczytuje ustawienia Windows i niczego nie zmienia.",
        "El arranque sin USB solo está disponible en el entorno de pruebas. Esta comprobación lee la configuración de Windows y no cambia nada."),
    "working": ("Проверяю состояние Windows…", "Checking Windows…", "Sprawdzam stan Windows…", "Comprobando Windows…"),
    "standard_user": (
        "Мастер запущен с обычными правами. Если Windows ограничит чтение, соответствующие проверки останутся неизвестными.",
        "The wizard is running with standard permissions. If Windows restricts access, the affected checks will remain unknown.",
        "Kreator działa ze zwykłymi uprawnieniami. Jeśli Windows ograniczy dostęp, odpowiednie wyniki pozostaną nieznane.",
        "El asistente se ejecuta con permisos estándar. Si Windows limita el acceso, las comprobaciones afectadas quedarán sin confirmar."),
    "access_denied": (
        "Windows закрыла доступ к части данных. Мастер не запрашивал права администратора.",
        "Windows denied access to some data. The wizard did not request administrator permissions.",
        "Windows odmówił dostępu do części danych. Kreator nie żądał uprawnień administratora.",
        "Windows denegó el acceso a algunos datos. El asistente no solicitó permisos de administrador."),
    "unfinished": ("Не все условия подтверждены", "Some conditions could not be confirmed", "Nie potwierdzono wszystkich warunków", "Quedan requisitos sin confirmar"),
    "supported": ("Все проверяемые условия выполнены", "The PC meets all checked conditions", "Spełniono wszystkie sprawdzone warunki", "El equipo cumple los requisitos comprobados"),
    "blocked": ("Есть неподдерживаемые условия", "Some requirements are unmet", "Niektóre wymagania nie są spełnione", "Faltan requisitos por cumplir"),
    "retry": ("Проверить ещё раз", "Check again", "Sprawdź ponownie", "Volver a comprobar"),
    "close": ("Закрыть", "Close", "Zamknij", "Cerrar"),
    "pass": ("Подтверждено", "Confirmed", "Potwierdzono", "Confirmado"),
    "fail": ("Не выполнено", "Unmet", "Niespełnione", "Incumplido"),
    "unknown": ("Неизвестно", "Unknown", "Nieznane", "Desconocido"),
    "quantity": ("Обнаружено {}. Требуется {}.", "Found {}. Required {}.", "Wykryto {}. Wymagane {}.", "Detectado {}. Se requiere {}."),
    "limit": ("Нужно минимум {}.", "At least {} is required.", "Wymagane co najmniej {}.", "Se requiere un mínimo de {}."),
    "available": ("Обнаружено {}. Нужно минимум {}.", "Found {}. At least {} is required.", "Wykryto {}. Wymagane co najmniej {}.", "Detectado {}. Se requiere un mínimo de {}."),
    "reported": ("Обнаружено {}.", "Found {}.", "Wykryto {}.", "Detectado {}."),
    "mib": ("МиБ", "MiB", "MiB", "MiB"),
    "gib": ("ГиБ", "GiB", "GiB", "GiB"),
}

LABELS = {
    "firmware": ("Режим UEFI", "UEFI boot mode", "Tryb rozruchu UEFI", "Modo de arranque UEFI"),
    "secure_boot": ("Secure Boot выключен", "Secure Boot is off", "Secure Boot wyłączony", "Arranque seguro desactivado"),
    "memory": ("Установлено не менее 8 ГиБ ОЗУ", "At least 8 GiB of installed RAM", "Co najmniej 8 GiB pamięci RAM", "Al menos 8 GiB de RAM instalada"),
    "disk": ("Ровно один внутренний диск", "Exactly one internal disk", "Dokładnie jeden dysk wewnętrzny", "Un único disco interno"),
    "gpt": ("Доступный диск с разметкой GPT", "Available GPT disk", "Dostępny dysk GPT", "Disco GPT disponible"),
    "esp": ("Один системный EFI-раздел на этом диске", "One EFI system partition on this disk", "Jedna partycja systemowa EFI na tym dysku", "Una partición del sistema EFI en este disco"),
    "esp_free": ("Не менее 160 МиБ свободно на EFI-разделе", "At least 160 MiB free on the EFI partition", "Co najmniej 160 MiB wolne na partycji EFI", "Al menos 160 MiB libres en la partición EFI"),
    "windows_ntfs": ("Работающая Windows на NTFS C: этого диска", "Running Windows on NTFS C: on this disk", "Windows działa z woluminu NTFS C: na tym dysku", "Windows se ejecuta en NTFS C: en este disco"),
    "dirty_bit": ("Нет отметки об ошибках NTFS", "NTFS dirty flag is clear", "Flaga niespójności NTFS jest wyłączona", "NTFS no está marcado como inconsistente"),
    "encryption": ("Том C: полностью расшифрован", "C: is fully decrypted", "Wolumin C: jest całkowicie odszyfrowany", "C: está completamente descifrado"),
    "windows_free": ("На C: хватает места под ISO и ещё 1 ГиБ", "C: has room for the ISO plus 1 GiB", "Na C: jest miejsce na ISO i dodatkowy 1 GiB", "Hay espacio para la ISO y 1 GiB adicional en C:"),
    "unallocated": ("Один нераспределённый участок от 24 ГиБ", "One unallocated extent of at least 24 GiB", "Jeden nieprzydzielony obszar co najmniej 24 GiB", "Un bloque sin asignar de al menos 24 GiB"),
}

DETAILS = {
    "disk_inventory": ("Списки дисков Windows неполные или не совпали.", "Windows returned incomplete or conflicting disk lists.",
                       "Listy dysków Windows są niepełne lub rozbieżne.", "Windows devolvió listas de discos incompletas o incompatibles."),
    "disk_bus": ("Не удалось подтвердить, что все остальные устройства съёмные.", "The other devices could not all be confirmed as removable.",
                 "Nie udało się potwierdzić, że wszystkie pozostałe urządzenia są wymienne.", "No se pudo confirmar que todos los demás dispositivos sean extraíbles."),
    "disk_unavailable": ("Диск в режиме только чтения или отключён.", "The disk is read-only or offline.",
                         "Dysk jest tylko do odczytu lub jest odłączony.", "El disco está desconectado o es de solo lectura."),
    "esp_format": ("Системный EFI-раздел использует другую файловую систему вместо FAT32.", "The EFI system partition uses a file system other than FAT32.",
                   "Partycja systemowa EFI używa systemu plików innego niż FAT32.", "La partición del sistema EFI usa un sistema de archivos distinto de FAT32."),
    "image_size": ("Размер выбранного ISO ещё неизвестен.", "The size of the selected ISO is unavailable.",
                   "Rozmiar wybranej ISO jest niedostępny.", "Aún se desconoce el tamaño de la ISO seleccionada."),
    "memory_reserved": (
        "Показан объём, видимый Windows. Учтён допуск до 256 МиБ на резерв оборудования.",
        "Using the RAM visible to Windows, with an allowance of up to 256 MiB for hardware reservation.",
        "Użyto pamięci widocznej w Windows z tolerancją do 256 MiB zarezerwowanych dla sprzętu.",
        "Se usa la RAM que ve Windows con un margen de hasta 256 MiB reservados para hardware."),
    ("firmware", "fail"): ("Windows запущена в режиме Legacy BIOS.", "Windows started in Legacy BIOS mode.",
                            "Windows działa w trybie Legacy BIOS.", "Windows se inició en modo BIOS heredado."),
    ("secure_boot", "fail"): ("Secure Boot включён.", "Secure Boot is enabled.", "Secure Boot jest włączony.", "El Arranque seguro está activado."),
    ("esp", "unknown"): (
        "Не удалось подтвердить EFI-раздел, который использует Windows.", "The EFI partition used by Windows could not be confirmed.",
        "Nie udało się potwierdzić partycji EFI używanej przez Windows.", "No se pudo confirmar qué partición EFI usa Windows."),
    ("esp", "fail"): (
        "Нужен ровно один EFI-раздел, с которого загружается Windows.", "Exactly one EFI partition used to start Windows is required.",
        "Wymagana jest jedna partycja EFI używana do rozruchu Windows.", "Se requiere una sola partición EFI usada para iniciar Windows."),
    ("esp_free", "unknown"): (
        "Windows не сообщила, сколько места свободно на EFI-разделе.", "Windows did not report the free space on the EFI partition.",
        "Windows nie podał wolnego miejsca na partycji EFI.", "Windows no indicó el espacio libre de la partición EFI."),
    ("windows_ntfs", "fail"): (
        "Текущая Windows должна использовать том NTFS C: на этом внутреннем диске.",
        "The current Windows installation must use NTFS C: on the internal disk.",
        "Bieżący Windows musi używać wewnętrznego woluminu NTFS C:.", "Windows debe usar el volumen NTFS C: del disco interno."),
    ("dirty_bit", "fail"): (
        "Windows отметила NTFS как потенциально несогласованную.", "Windows marked NTFS as potentially inconsistent.",
        "Windows oznaczył NTFS jako potencjalnie niespójny.", "Windows marcó NTFS como potencialmente inconsistente."),
    ("encryption", "fail"): (
        "C: зашифрован или преобразование ещё идёт. Приостановки защиты BitLocker недостаточно.",
        "C: is encrypted or undergoing conversion. Pausing BitLocker protection is insufficient.",
        "C: jest zaszyfrowany lub trwa konwersja. Wstrzymanie ochrony BitLocker nie wystarcza.",
        "C: está cifrado o sigue en conversión. Pausar la protección de BitLocker es insuficiente."),
    ("encryption", "unknown"): (
        "Windows не подтвердила полную расшифровку тома.", "Windows did not confirm full decryption.",
        "Windows nie potwierdził pełnego odszyfrowania.", "Windows no confirmó el descifrado completo."),
    ("unallocated", "fail"): (
        "Место внутри C: и сумма нескольких промежутков не учитываются.",
        "Free space inside C: and several separate gaps cannot satisfy this requirement.",
        "Wolne miejsce w C: ani suma kilku oddzielnych obszarów nie spełniają tego wymagania.",
        "El espacio en C: y varios huecos separados no cumplen este requisito."),
}
STATUS_COLOR = {"pass": "#78E6A0", "fail": "#FF8CBE", "unknown": "#FFBE5A"}


def translation(group, key, lang):
    return group[key][LANG_INDEX[lang]]


def byte_count(value, lang):
    base, unit = (nousb.GIB, "gib") if value >= nousb.GIB else (nousb.MIB, "mib")
    formatted = f"{value / base:.2f}".rstrip("0").rstrip(".")
    if lang != "en":
        formatted = formatted.replace(".", ",")
    return f"{formatted} {translation(TEXT, unit, lang)}"


def report_html(report, lang):
    def tr(key, *args):
        return translation(TEXT, key, lang).format(*args)

    chunks = []
    for check in report.checks:
        title = translation(LABELS, check.key, lang)
        detail = DETAILS.get(check.reason, DETAILS.get((check.key, check.state)))
        if check.actual is not None and check.key in {"disk", "esp"}:
            values = tr("quantity", check.actual, check.required)
        elif check.actual is not None and check.required is not None:
            values = tr("available", byte_count(check.actual, lang), byte_count(check.required, lang))
        elif check.actual is not None:
            values = tr("reported", byte_count(check.actual, lang))
        elif check.required is not None:
            values = tr("limit", byte_count(check.required, lang))
        else:
            values = ""
        description = " ".join(x for x in (detail[LANG_INDEX[lang]] if detail else "", values) if x)
        line = f'<b>{escape(title)}</b> · <span style="color:{STATUS_COLOR[check.state]}">{escape(tr(check.state))}</span>'
        chunks.append(f'<p>{line}<br>{escape(description)}</p>' if description else f'<p>{line}</p>')
    return "".join(chunks)


class NoUsbDialog(WorkAreaDialog):
    def __init__(self, parent, lang, iso_size):
        super().__init__(parent)
        self.lang = lang
        self.iso_size = iso_size
        self.worker = None
        self.close_pending = False
        self.setWindowTitle(self.t("title"))
        self.setObjectName("noUsb")
        self.size_for_screen()
        self.setStyleSheet("""
            QDialog#noUsb { background: #1E1218; }
            QTextBrowser { background: #2A1A22; border: 2px solid #0E080B; border-radius: 12px; padding: 8px; }
            QScrollBar:vertical { width: 10px; background: #1E1218; border-radius: 5px; }
            QScrollBar::handle:vertical { background: #835667; border-radius: 5px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        """)
        layout = QVBoxLayout(self)
        heading = QLabel(self.t("title"))
        heading.setObjectName("stage")
        heading.setWordWrap(True)
        layout.addWidget(heading)
        self.boundary = QLabel(self.t("experiment"))
        self.boundary.setObjectName("dim")
        self.boundary.setWordWrap(True)
        layout.addWidget(self.boundary)
        self.summary = QLabel()
        self.summary.setWordWrap(True)
        layout.addWidget(self.summary)
        self.details = QTextBrowser()
        self.details.setAccessibleName(self.t("title"))
        self.details.document().setDefaultStyleSheet("p { margin: 0 0 9px; }")
        layout.addWidget(self.details, 1)
        footer = QHBoxLayout()
        self.retry = QPushButton(self.t("retry"))
        self.retry.clicked.connect(self.check)
        footer.addWidget(self.retry)
        footer.addStretch()
        close = QPushButton(self.t("close"))
        close.clicked.connect(self.reject)
        footer.addWidget(close)
        layout.addLayout(footer)
        self.check()

    def t(self, key):
        return translation(TEXT, key, self.lang)

    def check(self):
        if self.worker is not None:
            return
        self.summary.setText(self.t("working"))
        self.summary.setStyleSheet("")
        self.boundary.setText(self.t("experiment"))
        self.details.clear()
        self.retry.setEnabled(False)
        self.worker = BootWorker(self, nousb.probe, self.iso_size)
        self.worker.finished.connect(self.finished_check)
        self.worker.start()

    def finished_check(self):
        worker, self.worker = self.worker, None
        report = worker.result or nousb.assess({}, self.iso_size)
        worker.deleteLater()
        if self.close_pending:
            super().reject()
            return
        if report.compatible:
            code, state = "supported", "pass"
        elif any(check.state == "fail" for check in report.checks):
            code, state = "blocked", "fail"
        else:
            code, state = "unfinished", "unknown"
        self.summary.setText(self.t(code))
        self.summary.setStyleSheet(f"QLabel {{ color: {STATUS_COLOR[state]}; font-weight: bold; }}")
        if report.denied and not report.compatible:
            self.boundary.setText(self.t("experiment") + "\n\n" + self.t("access_denied"))
        elif report.elevated is False:
            self.boundary.setText(self.t("experiment") + "\n\n" + self.t("standard_user"))
        self.details.setHtml(report_html(report, self.lang))
        self.details.verticalScrollBar().setValue(0)
        self.retry.setEnabled(True)

    def reject(self):
        if self.worker is not None:
            self.close_pending = True
            return
        super().reject()


def preflight_button(parent, lang, image_size):
    """Create the explicit read-only action in a Windows wizard."""
    button = QPushButton(translation(TEXT, "open", lang), parent)

    def show():
        dialog = NoUsbDialog(parent, lang, image_size())
        dialog.exec()
        dialog.deleteLater()

    button.clicked.connect(show)
    return button
