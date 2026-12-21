#!/usr/bin/env python3
"""The FurrOS desktop prompt for enabling incoming SSH."""
import json
import os
from pathlib import Path
import sys

from PySide6.QtCore import QProcess, Qt
from PySide6.QtWidgets import (
    QApplication, QDialog, QDialogButtonBox, QFormLayout, QLabel, QLineEdit,
    QMessageBox, QPlainTextEdit, QVBoxLayout,
)

from furros_academy import ui_lang


HELPER = "/usr/lib/furros/ssh-setup"
PKEXEC = "/usr/bin/pkexec"
TEXT = {
    "title": ("Настроить удалённый доступ (SSH)", "Set up remote access (SSH)",
              "Skonfiguruj dostęp zdalny (SSH)", "Configurar acceso remoto (SSH)",
                                                  "Fernzugriff (SSH) einrichten"),
    "intro": ("Разрешите вход в вашу учётную запись с другого устройства по SSH.",
              "Allow another device to connect to your account over SSH.",
              "Zezwól innemu urządzeniu na dostęp do swojego konta przez SSH.",
              "Permite que otro dispositivo acceda a tu cuenta por SSH.",
              "Erlaube einem anderen Gerät, sich per SSH an deinem Konto anzumelden."),
    "key_label": ("Публичный ключ клиента", "Client public key", "Klucz publiczny klienta", "Clave pública del cliente", "Öffentlicher Schlüssel des Clients"),
    "key_hint": ("Вставьте одну строку из файла .pub на другом устройстве.",
                 "Paste a single line from a .pub file on the other device.",
                 "Wklej jeden wiersz z pliku .pub z drugiego urządzenia.",
                 "Pega una línea del archivo .pub del otro dispositivo.",
                 "Füge eine einzelne Zeile aus einer .pub-Datei des anderen Geräts ein."),
    "network_label": ("Доверенный адрес или сеть", "Trusted address or network",
                      "Zaufany adres lub sieć", "Dirección o red de confianza",
                                                 "Vertrauenswürdige Adresse oder Netzwerk"),
    "network_hint": ("Например, 192.168.1.20 для одного устройства или 192.168.1.0/24 для домашней сети.",
                     "For example, 192.168.1.20 for one device or 192.168.1.0/24 for a home network.",
                     "Na przykład 192.168.1.20 dla jednego urządzenia lub 192.168.1.0/24 dla sieci domowej.",
                     "Por ejemplo, 192.168.1.20 para un dispositivo o 192.168.1.0/24 para una red doméstica.",
                     "Zum Beispiel 192.168.1.20 für ein einzelnes Gerät oder 192.168.1.0/24 für ein Heimnetz."),
    "enable": ("Включить SSH", "Enable SSH", "Włącz SSH", "Activar SSH", "SSH aktivieren"),
    "confirm": ("Включить вход по этому ключу с адреса или сети {0}? Понадобятся права администратора.",
                "Enable sign-in with this key from {0}? Administrator authentication is required.",
                "Włączyć logowanie tym kluczem z {0}? Wymagane są uprawnienia administratora.",
                "¿Activar el acceso con esta clave desde {0}? Se requiere autorización de administrador.",
                "Die Anmeldung mit diesem Schlüssel von {0} aktivieren? Dafür sind Administratorrechte nötig."),
    "working": ("Проверяю настройки и запускаю SSH…", "Checking the settings and starting SSH…",
                "Sprawdzanie ustawień i uruchamianie SSH…", "Comprobando los ajustes e iniciando SSH…",
                                                               "Einstellungen werden geprüft und SSH wird gestartet…"),
    "success": ("SSH включён. Подключитесь с доверенного устройства под своим именем пользователя.",
                "SSH is enabled. Connect from the trusted device using your login name.",
                "SSH jest włączony. Połącz się z zaufanego urządzenia przy użyciu swojej nazwy użytkownika.",
                "SSH está activado. Conéctate desde el dispositivo de confianza con tu nombre de usuario.",
                "SSH ist aktiviert. Verbinde dich vom vertrauenswürdigen Gerät mit deinem Benutzernamen."),
    "key": ("Вставьте один действительный публичный ключ OpenSSH из файла .pub.",
            "Paste one valid OpenSSH public key from a .pub file.",
            "Wklej jeden poprawny klucz publiczny OpenSSH z pliku .pub.",
            "Pega una clave pública OpenSSH válida desde un archivo .pub.",
            "Füge genau einen gültigen öffentlichen OpenSSH-Schlüssel aus einer .pub-Datei ein."),
    "network": ("Укажите действительный адрес одного устройства или подсеть локальной сети или VPN.",
                "Enter a valid address for one device or a subnet for a local network or VPN.",
                "Podaj poprawny adres jednego urządzenia albo podsieć lokalną lub VPN.",
                "Indica una dirección válida de un dispositivo o una subred local o de VPN.",
                "Gib eine gültige Adresse für ein einzelnes Gerät oder ein Teilnetz eines lokalen Netzwerks oder VPNs an."),
    "configured": ("SSH уже настроен, включён или использует нестандартные параметры. Проверьте текущие настройки SSH.",
                   "SSH is already configured, enabled or customized. Review the current SSH settings.",
                   "SSH jest już skonfigurowany, włączony lub zmodyfikowany. Sprawdź bieżące ustawienia SSH.",
                   "SSH ya está configurado, activado o personalizado. Revisa los ajustes actuales de SSH.",
                   "SSH ist bereits eingerichtet, aktiviert oder angepasst. Prüfe die aktuellen SSH-Einstellungen."),
    "packages": ("Для мастера нужны пакеты openssh и ufw.", "The wizard needs the openssh and ufw packages.",
                 "Kreator wymaga pakietów openssh i ufw.", "El asistente requiere los paquetes openssh y ufw.",
                                                            "Der Assistent benötigt die Pakete openssh und ufw."),
    "firewall": ("Включите UFW и задайте запрет входящих по умолчанию, затем повторите настройку.",
                 "Enable UFW with a deny or reject policy for incoming traffic, then try again.",
                 "Włącz UFW z regułą domyślną blokującą ruch przychodzący, a następnie spróbuj ponownie.",
                 "Activa UFW con una política de bloqueo para el tráfico entrante y vuelve a intentarlo.",
                 "Aktiviere UFW mit einer blockierenden Standardregel für eingehenden Verkehr und versuche es erneut."),
    "local": ("Мастер доступен в локальном сеансе установленной FurrOS.",
              "The wizard is available in a local session on an installed FurrOS system.",
              "Kreator jest dostępny w lokalnej sesji zainstalowanego systemu FurrOS.",
              "El asistente está disponible en una sesión local de un sistema FurrOS instalado.",
              "Der Assistent ist in einer lokalen Sitzung eines installierten FurrOS-Systems verfügbar."),
    "busy": ("Мастер уже выполняет настройку в другом окне.", "Another SSH setup is running.",
             "Konfiguracja SSH jest już uruchomiona w innym oknie.", "Hay otra configuración de SSH en curso.",
                                                                      "Eine andere SSH-Einrichtung läuft bereits in einem anderen Fenster."),
    "auth": ("Настройка отменена или права администратора не предоставлены.",
             "Setup was cancelled or administrator authorization was not granted.",
             "Konfiguracja została anulowana lub nie przyznano uprawnień administratora.",
             "Se canceló la configuración o no se concedió autorización de administrador.",
             "Die Einrichtung wurde abgebrochen oder die Administratorrechte wurden nicht erteilt."),
    "rollback": ("Не удалось завершить восстановление. Проверьте службу sshd и настройки UFW.",
                 "Recovery did not complete. Check the sshd service and UFW settings.",
                 "Nie udało się dokończyć przywracania. Sprawdź usługę sshd i ustawienia UFW.",
                 "No se completó la recuperación. Comprueba el servicio sshd y los ajustes de UFW.",
                 "Die Wiederherstellung wurde nicht abgeschlossen. Prüfe den sshd-Dienst und die UFW-Einstellungen."),
    "system": ("Не удалось настроить SSH. Проверьте журнал службы sshd и настройки UFW.",
               "SSH setup failed. Check the sshd journal and UFW settings.",
               "Nie udało się skonfigurować SSH. Sprawdź dziennik usługi sshd i ustawienia UFW.",
               "No se pudo configurar SSH. Revisa el registro del servicio sshd y los ajustes de UFW.",
               "SSH konnte nicht eingerichtet werden. Prüfe das sshd-Journal und die UFW-Einstellungen."),
}


def translate(lang, name):
    return TEXT[name][{"ru": 0, "en": 1, "pl": 2, "es": 3, "de": 4}.get(lang, 1)]


def setup_available():
    return sys.platform.startswith("linux") and not Path("/run/archiso").exists() and os.access(HELPER, os.X_OK)


class SshSetup(QDialog):
    def __init__(self, lang, parent=None):
        super().__init__(parent)
        self.lang = lang
        self.setWindowTitle(self.text("title"))
        self.resize(540, 330)
        self.proc = QProcess(self)
        self.proc.started.connect(self.send_request)
        self.proc.finished.connect(self.finished_setup)
        self.proc.errorOccurred.connect(self.process_error)

        self.key = QPlainTextEdit(placeholderText="ssh-ed25519 …")
        self.key.setMaximumHeight(80)
        self.network = QLineEdit(placeholderText="192.168.1.20", maxLength=64)
        for field in (self.key, self.network):
            field.textChanged.connect(self.update_button)
        form = QFormLayout()
        form.addRow(self.text("key_label"), self.key)
        form.addRow("", self.description("key_hint"))
        form.addRow(self.text("network_label"), self.network)
        form.addRow("", self.description("network_hint"))

        self.status = self.description(None)
        self.buttons = QDialogButtonBox(QDialogButtonBox.Cancel)
        self.apply_button = self.buttons.addButton(self.text("enable"), QDialogButtonBox.ActionRole)
        self.apply_button.clicked.connect(self.apply)
        self.buttons.rejected.connect(self.reject)
        layout = QVBoxLayout(self)
        layout.addWidget(self.description("intro"))
        layout.addLayout(form)
        layout.addWidget(self.status)
        layout.addStretch()
        layout.addWidget(self.buttons)
        self.update_button()

    def text(self, name):
        return translate(self.lang, name)

    def description(self, name):
        return QLabel(self.text(name) if name else "", wordWrap=True, textFormat=Qt.PlainText)

    def update_button(self):
        self.apply_button.setEnabled(
            bool(self.key.toPlainText().strip()) and bool(self.network.text().strip())
            and self.proc.state() == QProcess.NotRunning
        )

    def apply(self):
        network = self.network.text().strip()
        key = self.key.toPlainText().strip()
        if len(key) > 16000:
            self.status.setText(self.text("key"))
            return
        confirm = QMessageBox(QMessageBox.Question, self.text("title"),
                              self.text("confirm").format(network),
                              QMessageBox.Yes | QMessageBox.Cancel, self)
        confirm.setTextFormat(Qt.PlainText)
        confirm.setDefaultButton(QMessageBox.Cancel)
        if confirm.exec() != QMessageBox.Yes:
            return
        self.request = json.dumps({"key": key, "network": network}, ensure_ascii=False).encode("utf-8")
        self.set_busy(True)
        self.status.setText(self.text("working"))
        self.proc.start(PKEXEC, ["--disable-internal-agent", HELPER])

    def send_request(self):
        self.proc.write(self.request)
        self.proc.closeWriteChannel()
        self.request = b""

    def set_busy(self, busy):
        self.key.setEnabled(not busy)
        self.network.setEnabled(not busy)
        self.buttons.button(QDialogButtonBox.Cancel).setEnabled(not busy)
        if busy:
            self.apply_button.setEnabled(False)
        else:
            self.update_button()

    def finished_setup(self, code, status):
        result = bytes(self.proc.readAllStandardOutput()).decode("ascii", "replace").strip()
        self.proc.readAllStandardError()
        self.set_busy(False)
        if status == QProcess.NormalExit and code == 0:
            QMessageBox.information(self, self.text("title"), self.text("success"))
            self.accept()
        else:
            error = "auth" if code in (126, 127) else result
            known = {"auth", "busy", "configured", "firewall", "key", "local", "network", "packages", "rollback"}
            self.status.setText(self.text(error if error in known else "system"))

    def process_error(self, error):
        if error == QProcess.FailedToStart:
            self.request = b""
            self.set_busy(False)
            self.status.setText(self.text("system"))

    def reject(self):
        if self.proc.state() == QProcess.NotRunning:
            super().reject()


def main():
    app = QApplication(sys.argv)
    app.setDesktopFileName("furros-ssh-setup")
    lang = ui_lang()
    if not setup_available():
        QMessageBox.warning(None, translate(lang, "title"), translate(lang, "local"))
        return 1
    SshSetup(lang).exec()
    return 0


if __name__ == "__main__":
    sys.exit(main())
