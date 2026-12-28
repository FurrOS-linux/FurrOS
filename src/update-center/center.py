#!/usr/bin/python3
"""FurrOS update center. Package operations belong to the system updater."""

import os
from pathlib import Path
import platform
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from furros_language import ui_lang  # noqa: E402

UPDATER = "/usr/local/bin/furros-update"
CENTER = "/usr/lib/furros/update-center/center.py"
SNAPPER = "/usr/bin/snapper"
BTRFS_ASSISTANT = "/usr/share/applications/btrfs-assistant.desktop"
MIGRATION = "https://github.com/FurrOS-linux/FurrOS/tree/main/tools/migration"
EFI_VARS = Path("/sys/firmware/efi/efivars")
LOADER_GUID = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f"
BOOTCTL = "/usr/bin/bootctl"
PKEXEC = "/usr/bin/pkexec"
BOOT_TIMEOUTS = ("5", "10", "20", "30", "60")
TERMINALS = {
    "alacritty": "-e", "kitty": "--", "foot": "-e", "konsole": "-e",
    "kgx": "--", "gnome-terminal": "--", "xfce4-terminal": "-x",
    "mate-terminal": "-x", "qterminal": "-e", "deepin-terminal": "-e",
    "cosmic-term": "-e", "xterm": "-e",
    "x-terminal-emulator": "-e",
}


def loader_var(name, directory=EFI_VARS):
    try:
        # efivarfs starts each file with four bytes of EFI attributes.
        with (directory / f"{name}-{LOADER_GUID}").open("rb") as stream:
            data = stream.read(65537)
        if not 4 < len(data) <= 65536 or len(data) % 2:
            return ""
        return data[4:].decode("utf-16-le").rstrip("\0")
    except (OSError, UnicodeError):
        return ""


def furrboot_choices(directory=EFI_VARS):
    if not loader_var("LoaderInfo", directory).startswith("FurrBoot "):
        return None
    entries = frozenset(loader_var("LoaderEntries", directory).split("\0"))
    if not entries.difference({""}):
        return None
    choices = {"": "boot_reset"}
    for entry, label in (("furros.conf", "FurrOS"), ("auto-windows", "Windows")):
        if entry in entries:
            choices[entry] = label
    return choices


def furrboot_command(field, value, directory=EFI_VARS):
    choices = furrboot_choices(directory)
    if choices is None:
        raise ValueError("FurrBoot did not publish boot entries")
    if field == "default" and value in choices:
        return [BOOTCTL, "set-default", value]
    if field == "timeout" and (value in BOOT_TIMEOUTS or value == ""):
        return [BOOTCTL, "set-timeout", value]
    raise ValueError("Unsupported FurrBoot setting")


def run(*args, timeout=8):
    return subprocess.run(
        args, check=True, capture_output=True, stdin=subprocess.DEVNULL,
        text=True, errors="replace", timeout=timeout,
    ).stdout.strip()


def stock_legacy_mirror(server):
    address = urlsplit(server)
    path = unquote(address.path).lower()
    if address.hostname in {"furros.xyz", "furros.online", "furros.ru"}:
        return bool(re.match(r"^/repo/1\.0-beta\.(?:4\.2|4\.3(?:\.2)?)(?:/|$)", path))
    return address.hostname == "github.com" and bool(re.match(
        r"^/furros-linux/furros/releases/download/v1\.0-beta\.(?:4\.2|4\.3(?:\.2)?)(?:/|$)", path
    ))


def readiness():
    if os.geteuid() == 0:
        return "root"
    if Path("/run/archiso").is_dir() or Path("/usr/share/furros/ubuntu-live").is_file():
        return "live"
    try:
        if "systemd.volatile=overlay" in Path("/proc/cmdline").read_text().split():
            return "snapshot"
        release = platform.freedesktop_os_release()
        if release.get("ID") != "furros":
            return "unknown"
        base = release.get("ID_LIKE", "").split()
        if "ubuntu" in base:
            return "ubuntu" if os.access(UPDATER, os.X_OK) else "missing"
        if "arch" not in base:
            return "unknown"
        repositories = run("/usr/bin/pacman-conf", "--repo-list").splitlines()
        version = release.get("VERSION_ID", "")
        if "furros" not in repositories:
            return "no_repo"
        mirrors = run("/usr/bin/pacman-conf", "--repo", "furros", "Server").splitlines()
        if not mirrors:
            return "no_repo"
        if any(stock_legacy_mirror(server) for server in mirrors):
            return "migration"
        if re.fullmatch(r"1\.0-beta\.(?:[1-3](?:\.\d+)*|4(?:\.[012](?:\.\d+)*|\.3(?:\.2)?)?)", version):
            return "migration"
        signatures = run("/usr/bin/pacman-conf", "--repo", "furros", "SigLevel")
        if not signatures:
            signatures = run("/usr/bin/pacman-conf", "SigLevel")
        if not {"PackageRequired", "PackageTrustedOnly", "DatabaseRequired",
                "DatabaseTrustedOnly"}.issubset(signatures.splitlines()):
            return "signatures"
        trusted = Path("/usr/share/pacman/keyrings/furros-trusted").read_text().splitlines()
        fingerprints = {line.partition(":")[0].lower() for line in trusted
                        if re.fullmatch(r"[a-fA-F0-9]{40}", line.partition(":")[0])}
        revoked = Path("/usr/share/furros/revoked-signers")
        if revoked.is_file() and fingerprints.intersection(
            revoked.read_text().lower().splitlines()
        ):
            return "migration"
        if not fingerprints:
            return "signatures"
        return "arch" if os.access(UPDATER, os.X_OK) else "missing"
    except (OSError, ValueError, subprocess.SubprocessError):
        return "unknown"


COPY = {
    "title": ("FurrOS Update Center", "Центр обновлений FurrOS"),
    "drivers": ("Driver recommendations", "Рекомендации по драйверам"),
    "no_drivers": ("No additional drivers were recommended.", "Дополнительные драйверы не рекомендованы."),
    "apps": ("Open app store", "Открыть магазин приложений"),
    "appearance": ("Appearance", "Оформление"),
    "mirrors": ("Mirror status", "Состояние зеркал"),
    "open_failed": ("Could not open the selected tool.", "Не удалось открыть выбранную программу."),
    "boot_settings": ("FurrBoot settings", "Настройки FurrBoot"),
    "boot_default": ("Default system", "Система по умолчанию"),
    "boot_timeout": ("Time to choose a system", "Время на выбор системы"),
    "boot_reset": ("Use FurrBoot configuration", "Использовать настройки FurrBoot"),
    "boot_choose": ("Choose a setting", "Выберите значение"),
    "boot_save": ("Apply", "Применить"),
    "boot_confirm": ("Apply “{}” for future starts?", "Применить «{}» для следующих запусков?"),
    "boot_saved": ("FurrBoot setting saved.", "Настройка FurrBoot сохранена."),
    "boot_failed": ("Could not change the FurrBoot setting.", "Не удалось изменить настройку FurrBoot."),
    "boot_unavailable": ("Boot into FurrOS through FurrBoot to see these settings.",
                         "Запустите FurrOS через FurrBoot, чтобы открыть эти настройки."),
    "boot_seconds": ("{} s", "{} с"),
    "check": ("&Check for updates", "&Проверить обновления"),
    "install": ("&Open update in terminal", "&Открыть обновление в терминале"),
    "guide": ("&Recovery and rollback", "&Восстановление и откат"),
    "migration_link": ("Migration instructions", "Инструкция по переходу на новую версию"),
    "working": ("Reading system configuration…", "Проверка настроек системы…"),
    "checking": ("Checking available updates…", "Проверка доступных обновлений…"),
    "root": ("Open the update center from a regular desktop account.",
             "Откройте центр обновлений из обычной учётной записи."),
    "snapshot": ("Temporary snapshot. Save files elsewhere and boot the regular FurrOS entry before updating.",
                 "Временный снимок. Сохраните файлы отдельно и выберите обычный пункт FurrOS перед обновлением."),
    "live": ("Boot the installed system before checking or installing updates.",
             "Загрузите установленную систему для проверки или установки обновлений."),
    "unknown": ("Could not verify the installed FurrOS edition or configuration.",
                "Не удалось определить редакцию FurrOS или проверить настройки системы."),
    "missing": ("The FurrOS command-line updater is missing.",
                "Команда обновления FurrOS отсутствует."),
    "no_repo": ("The FurrOS Arch repository is missing or has no servers. Review migration guidance.",
                "Репозиторий FurrOS Arch не настроен или не содержит серверов. См. инструкцию по миграции."),
    "migration": ("The Arch release, mirror list or retired signing key requires migration review. Back up your files, review the supported paths and verify the release signature.",
                  "Версия Arch, зеркала или отозванный ключ требуют проверки миграции. Сохраните резервную копию, проверьте поддерживаемый путь и подпись выпуска."),
    "signatures": ("The FurrOS repository must require trusted package and database signatures.",
                   "Для пакетов и базы репозитория FurrOS требуются доверенные подписи."),
    "ubuntu": ("Ubuntu LTS · The check uses cached APT lists and queries Flatpak when installed. The updater refreshes APT lists.",
               "Ubuntu LTS · Проверка использует локальные списки APT и запрашивает Flatpak, если он установлен. Обновлятор сам освежит списки APT."),
    "arch": ("Arch · The check counts Pacman packages. Installation can also update AUR and Flatpak.",
             "Arch · Проверка считает пакеты Pacman. Установка может также обновить AUR и Flatpak."),
    "count": ("Updates reported: {}", "Обновлений по результатам проверки: {}"),
    "check_output": ("Update check output", "Вывод проверки обновлений"),
    "check_failed": ("The update check failed. Review the updater output below.",
                     "Проверка обновлений завершилась с ошибкой. См. вывод ниже."),
    "confirm": ("Save your work and back up your files. Open the system updater? Review its prompts before accepting changes.",
                "Сохраните работу и сделайте резервную копию. Открыть обновлятор? Прочитайте запросы в терминале перед подтверждением."),
    "terminal": ("Follow the prompts in the terminal. The result appears there.",
                 "Следуйте запросам в терминале. Там же появится результат."),
    "terminal_error": ("Could not open a supported terminal.",
                       "Не удалось открыть поддерживаемый терминал."),
    "snapshot_manager": ("Open Btrfs Assistant", "Открыть Btrfs Assistant"),
    "list_snapshots": ("List Snapper snapshots in terminal", "Список снимков Snapper в терминале"),
    "snapshot_error": ("Could not open the snapshot tool.", "Не удалось открыть средство работы со снимками."),
    "finished": ("The updater finished. Review its output above.",
                 "Обновлятор завершил работу. Проверьте вывод выше."),
    "failed": ("The updater stopped with an error. Read the output above before retrying.",
               "Обновлятор остановился с ошибкой. Прочитайте вывод выше перед повторным запуском."),
    "active": ("An update from this center is already running.",
               "Обновление из этого центра уже запущено."),
    "result": ("Exit status: {}. Press Enter to close.",
               "Код завершения: {}. Нажмите Enter, чтобы закрыть."),
    "recovery": (
        "Before updating, back up your files to a separate drive and verify that the Live USB boots. "
        "If Snapper is configured, list snapshots with sudo snapper -c root list and identify one from before the update.\n\n"
        "If the update fails, keep the terminal output and review the first error. "
        "Pacman records package changes in /var/log/pacman.log. APT records transactions in /var/log/apt/history.log and /var/log/dpkg.log. "
        "Resolve signature errors using the trusted release instructions.\n\n"
        "If boot fails, try a previously working kernel or recovery entry if the boot menu offers one. "
        "For Ubuntu APT, furros-update creates a Snapper snapshot only when root is configured in Snapper. "
        "When you have a known-good snapshot, use the recovery procedure for your Btrfs layout and restore matching boot files if they live on a separate filesystem. "
        "If there is no usable snapshot, boot the Live USB and recover your system and data from your backup.",
        "Перед обновлением сохраните данные на отдельном диске и проверьте запуск Live USB. "
        "Если настроен Snapper, выполните sudo snapper -c root list и найдите снимок, созданный до обновления.\n\n"
        "При ошибке сохраните вывод терминала и найдите первое сообщение об ошибке. "
        "Pacman пишет изменения пакетов в /var/log/pacman.log. Журналы APT находятся в /var/log/apt/history.log и /var/log/dpkg.log. "
        "При ошибках подписей следуйте инструкциям доверенного выпуска.\n\n"
        "Если система не загружается, выберите предыдущее рабочее ядро или пункт восстановления, если он доступен. "
        "На Ubuntu furros-update создаёт снимок только при настроенном профиле Snapper для корня. "
        "При наличии рабочего снимка действуйте по процедуре для вашей схемы Btrfs и восстановите соответствующие файлы загрузки, если они находятся на отдельной файловой системе. "
        "Если пригодного снимка нет, загрузитесь с Live USB и восстановите систему и данные из резервной копии."
    ),
}


def tr(key):
    return COPY[key][ui_lang() == "ru"]


def terminal_command(action="--terminal"):
    configured = Path(os.environ.get("TERMINAL", "")).name
    candidates = [configured, "x-terminal-emulator", "konsole", "xfce4-terminal", *TERMINALS]
    for program in candidates:
        if program in TERMINALS:
            executable = f"/usr/bin/{program}"
            if os.access(executable, os.X_OK):
                return [executable, TERMINALS[program], CENTER, action]
    raise FileNotFoundError


def terminal_update():
    """Revalidate in the terminal and keep updater output visible."""
    if not sys.stdin.isatty():
        return 2
    state = readiness()
    if state not in {"arch", "ubuntu"}:
        print(tr(state))
        status = 1
    else:
        import fcntl

        try:
            runtime = Path(os.environ["XDG_RUNTIME_DIR"])
            if not runtime.is_absolute() or runtime.stat().st_uid != os.geteuid():
                raise OSError
            flags = os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW
            with os.fdopen(os.open(runtime / "furros-update-center.lock", flags, 0o600), "w") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                status = subprocess.run([UPDATER]).returncode
        except BlockingIOError:
            print(tr("active"))
            status = 1
        except (KeyError, OSError):
            print(tr("unknown"))
            status = 1
        except KeyboardInterrupt:
            status = 130
        else:
            print(tr("finished" if status == 0 else "failed"))
    return keep_terminal_open(status)


def keep_terminal_open(status):
    if status < 0:
        status = 128 - status
    try:
        input(tr("result").format(status) + " ")
    except (EOFError, KeyboardInterrupt):
        pass
    return status


def snapshot_command():
    if os.access("/usr/bin/gio", os.X_OK) and Path(BTRFS_ASSISTANT).is_file():
        return "snapshot_manager", ["/usr/bin/gio", "launch", BTRFS_ASSISTANT]
    if os.access(SNAPPER, os.X_OK):
        return "list_snapshots", terminal_command("--snapshots")
    return None


def terminal_snapshots():
    if os.geteuid() == 0 or not sys.stdin.isatty():
        return 2
    try:
        status = subprocess.run(["/usr/bin/sudo", SNAPPER, "-c", "root", "list"]).returncode
    except OSError:
        print(tr("snapshot_error"))
        status = 1
    except KeyboardInterrupt:
        status = 130
    return keep_terminal_open(status)


def gui():
    from PySide6.QtCore import QProcess, QThread, Qt, QUrl, Slot
    from PySide6.QtGui import QDesktopServices, QIcon
    from PySide6.QtWidgets import (QApplication, QComboBox, QDialog, QDialogButtonBox, QLabel,
                                   QMessageBox, QPushButton, QPlainTextEdit, QVBoxLayout, QWidget,
                                   QHBoxLayout)

    class Probe(QThread):
        def run(self):
            state = readiness()
            result = details = ""
            if self.check and state in {"arch", "ubuntu"}:
                try:
                    count = run(UPDATER, "--check", timeout=90)
                    if not re.fullmatch(r"[0-9]+", count):
                        raise ValueError
                    result = tr("count").format(count)
                except subprocess.CalledProcessError as error:
                    result, details = tr("check_failed"), error.stderr.strip()[:4000]
                except (OSError, ValueError, subprocess.TimeoutExpired):
                    result = tr("check_failed")
            self.result = state, result, details

    class Window(QWidget):
        def __init__(self):
            super().__init__()
            self.setWindowTitle(tr("title"))
            self.resize(590, 330)
            layout = QVBoxLayout(self)
            self.status = QLabel()
            self.status.setTextFormat(Qt.TextFormat.PlainText)
            self.status.setWordWrap(True)
            self.status.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse
                                                | Qt.TextInteractionFlag.TextSelectableByKeyboard)
            layout.addWidget(self.status)
            self.details = QPlainTextEdit()
            self.details.setAccessibleName(tr("check_output"))
            self.details.setReadOnly(True)
            self.details.hide()
            layout.addWidget(self.details)
            self.link = QLabel(f'<a href="{MIGRATION}">{tr("migration_link")}</a>')
            self.link.setOpenExternalLinks(True)
            self.link.setTextInteractionFlags(Qt.TextInteractionFlag.LinksAccessibleByMouse
                                              | Qt.TextInteractionFlag.LinksAccessibleByKeyboard)
            self.link.hide()
            layout.addWidget(self.link)
            layout.addStretch()
            self.check_button = QPushButton(tr("check"))
            self.install_button = QPushButton(tr("install"))
            help_button = QPushButton(tr("guide"))
            for button in (self.check_button, self.install_button, help_button):
                layout.addWidget(button)
            tools = QHBoxLayout()
            layout.addLayout(tools)
            for label, paths in (
                ("appearance", ("/usr/local/bin/furros-customization",)),
                ("apps", ("/usr/bin/plasma-discover", "/usr/bin/gnome-software", "/usr/bin/pamac-manager")),
            ):
                path = next((path for path in paths if os.access(path, os.X_OK)), None)
                if path:
                    launch = QPushButton(tr(label))
                    launch.clicked.connect(lambda _, program=path: self.launch(program))
                    tools.addWidget(launch)
            mirrors = QPushButton(tr("mirrors"))
            mirrors.clicked.connect(lambda: QDesktopServices.openUrl(
                QUrl("https://furros.xyz/downloads/status/index.html")))
            tools.addWidget(mirrors)
            self.boot = QPushButton(tr("boot_settings"))
            self.boot.clicked.connect(self.boot_settings)
            self.boot.hide()
            layout.addWidget(self.boot)
            self.drivers = QPushButton(tr("drivers"))
            self.drivers.hide()
            self.drivers.clicked.connect(self.driver_report)
            layout.addWidget(self.drivers)
            self.worker = Probe(self)
            self.worker.finished.connect(self.complete)
            self.check_button.clicked.connect(lambda: self.probe(True))
            self.install_button.clicked.connect(self.install)
            help_button.clicked.connect(self.recovery)
            self.probe(False)

        def probe(self, check):
            self.check_button.setEnabled(False)
            self.install_button.setEnabled(False)
            self.status.setText(tr("checking" if check else "working"))
            self.details.hide()
            self.worker.check = check
            self.worker.start()

        @Slot()
        def complete(self):
            state, result, output = self.worker.result
            self.status.setText("\n\n".join(filter(None, (tr(state), result))))
            self.status.setFocus()
            self.details.setPlainText(output)
            self.details.setVisible(bool(output))
            self.link.setVisible(state in {"migration", "no_repo", "signatures"})
            self.check_button.setEnabled(state in {"arch", "ubuntu"})
            self.install_button.setEnabled(state in {"arch", "ubuntu"})
            driver_command = {
                "arch": ("/usr/local/bin/furros-drivers",),
                "ubuntu": ("/usr/bin/ubuntu-drivers", "devices"),
            }.get(state)
            self.driver_command = driver_command
            self.drivers.setVisible(driver_command is not None and os.access(driver_command[0], os.X_OK))
            self.boot.setVisible(state in {"arch", "ubuntu"} and os.access(BOOTCTL, os.X_OK)
                                 and os.access(PKEXEC, os.X_OK) and bool(furrboot_choices()))

        def launch(self, program):
            opened, _ = QProcess.startDetached(program)
            if not opened:
                QMessageBox.warning(self, tr("title"), tr("open_failed"))

        @Slot()
        def boot_settings(self):
            entries = furrboot_choices()
            if not entries:
                QMessageBox.warning(self, tr("boot_settings"), tr("boot_unavailable"))
                return
            class BootDialog(QDialog):
                def reject(self):
                    if process.state() == QProcess.ProcessState.NotRunning:
                        super().reject()

            dialog = BootDialog(self)
            dialog.setWindowTitle(tr("boot_settings"))
            layout = QVBoxLayout(dialog)
            rows = QWidget(dialog)
            fields = QVBoxLayout(rows)
            layout.addWidget(rows)
            status = QLabel()
            status.setTextFormat(Qt.TextFormat.PlainText)
            status.setWordWrap(True)
            layout.addWidget(status)
            actions = QDialogButtonBox(QDialogButtonBox.StandardButton.Close)
            actions.rejected.connect(dialog.reject)
            layout.addWidget(actions)
            process = QProcess(dialog)
            process.setProcessChannelMode(QProcess.ProcessChannelMode.MergedChannels)

            def finish(code, _status):
                output = bytes(process.readAllStandardOutput()).decode("utf-8", errors="replace").strip()
                status.setText(tr("boot_saved") if code == 0 else "\n".join(filter(None, (tr("boot_failed"), output[:2000]))))
                rows.setEnabled(True)
                actions.setEnabled(True)

            process.finished.connect(finish)
            process.errorOccurred.connect(lambda _: finish(1, None))

            def apply(field, value, label):
                if value is None:
                    return
                try:
                    args = furrboot_command(field, value)
                except ValueError:
                    status.setText(tr("boot_unavailable"))
                    return
                if QMessageBox.question(dialog, tr("boot_settings"), tr("boot_confirm").format(label),
                                        QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                                        QMessageBox.StandardButton.No) != QMessageBox.StandardButton.Yes:
                    return
                rows.setEnabled(False)
                actions.setEnabled(False)
                status.clear()
                process.start(PKEXEC, args)

            for field, options in (
                ("default", [(value, tr(label) if label in COPY else label) for value, label in entries.items()]),
                ("timeout", [("", tr("boot_reset")), *((value, tr("boot_seconds").format(value))
                                                       for value in BOOT_TIMEOUTS)]),
            ):
                title = QLabel(tr(f"boot_{field}"))
                fields.addWidget(title)
                row = QHBoxLayout()
                fields.addLayout(row)
                combo = QComboBox()
                title.setBuddy(combo)
                combo.addItem(tr("boot_choose"), None)
                for value, label in options:
                    combo.addItem(label, value)
                variable = "LoaderEntryDefault" if field == "default" else "LoaderConfigTimeout"
                current = combo.findData(loader_var(variable))
                combo.setCurrentIndex(max(0, current))
                row.addWidget(combo, 1)
                save = QPushButton(tr("boot_save"))
                save.setEnabled(False)
                combo.currentIndexChanged.connect(lambda index, button=save: button.setEnabled(index > 0))
                save.clicked.connect(lambda _, setting=field, selection=combo:
                                     apply(setting, selection.currentData(), selection.currentText()))
                row.addWidget(save)
            dialog.exec()

        @Slot()
        def driver_report(self):
            dialog = QDialog(self)
            dialog.setWindowTitle(tr("drivers"))
            dialog.resize(640, 430)
            layout = QVBoxLayout(dialog)
            report = QPlainTextEdit(tr("working"))
            report.setReadOnly(True)
            layout.addWidget(report)
            actions = QDialogButtonBox(QDialogButtonBox.StandardButton.Close)
            actions.rejected.connect(dialog.reject)
            layout.addWidget(actions)
            probe = QProcess(dialog)
            probe.setProcessChannelMode(QProcess.ProcessChannelMode.MergedChannels)

            def finish(code, _status):
                result = bytes(probe.readAllStandardOutput()).decode("utf-8", errors="replace").strip()
                report.setPlainText(result or (tr("open_failed") if code else tr("no_drivers")))

            probe.finished.connect(finish)
            probe.errorOccurred.connect(lambda _: report.setPlainText(tr("open_failed")))
            program, *args = self.driver_command
            probe.start(program, args)
            dialog.exec()
            if probe.state() != QProcess.ProcessState.NotRunning:
                probe.kill()
                probe.waitForFinished(1000)

        @Slot()
        def install(self):
            answer = QMessageBox.question(self, tr("title"), tr("confirm"),
                                          QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                                          QMessageBox.StandardButton.No)
            if answer == QMessageBox.StandardButton.Yes:
                try:
                    program, *args = terminal_command()
                    opened, _ = QProcess.startDetached(program, args)
                    self.status.setText(tr("terminal" if opened else "terminal_error"))
                except OSError:
                    self.status.setText(tr("terminal_error"))
                self.status.setFocus()

        @Slot()
        def recovery(self):
            dialog = QDialog(self)
            dialog.setWindowTitle(tr("guide").replace("&", ""))
            dialog.resize(640, 430)
            content = QVBoxLayout(dialog)
            text = QPlainTextEdit(tr("recovery"))
            text.setAccessibleName(dialog.windowTitle())
            text.setReadOnly(True)
            content.addWidget(text)
            actions = QDialogButtonBox(QDialogButtonBox.StandardButton.Close)
            actions.rejected.connect(dialog.reject)
            content.addWidget(actions)
            if os.geteuid() != 0:
                try:
                    snapshot = snapshot_command()
                except OSError:
                    snapshot = None
                if snapshot:
                    label, command = snapshot
                    button = actions.addButton(tr(label), QDialogButtonBox.ButtonRole.ActionRole)

                    def launch_snapshot():
                        opened, _ = QProcess.startDetached(command[0], command[1:])
                        if not opened:
                            QMessageBox.warning(dialog, dialog.windowTitle(), tr("snapshot_error"))

                    button.clicked.connect(launch_snapshot)
            dialog.exec()

    app = QApplication(sys.argv)
    app.setApplicationName(tr("title"))
    app.setWindowIcon(QIcon.fromTheme("system-software-update"))
    window = Window()
    window.show()
    try:
        return app.exec()
    finally:
        window.worker.wait()


if __name__ == "__main__":
    if sys.argv[1:] == ["--terminal"]:
        sys.exit(terminal_update())
    if sys.argv[1:] == ["--snapshots"]:
        sys.exit(terminal_snapshots())
    native = "/usr/local/bin/furros-control-center"
    if not sys.argv[1:] and os.access(native, os.X_OK):
        try:
            os.execv(native, [native, "--section", "updates"])
        except OSError:
            pass  # Keep the older GUI usable during a partial upgrade.
    sys.exit(gui())
