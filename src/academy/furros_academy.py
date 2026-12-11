#!/usr/bin/env python3
"""Lapa's School (furros-academy): the FurrOS tutorial app. The native Qt lesson reader."""
import os
import platform
import shutil
import signal
import subprocess
import sys
import webbrowser
from pathlib import Path
from urllib.parse import urlencode

HERE = Path(__file__).resolve().parent
WEB = HERE / "web"
LINUX = platform.system() == "Linux"
ROOT = Path(os.environ.get("FURROS_ROOT", "/" if LINUX else HERE.parents[1] / "profile/airootfs"))
SHARE = ROOT / "usr/share/furros"


def detect_desktop():
    cur = os.environ.get("XDG_CURRENT_DESKTOP", "").lower()
    for key, names in [("kde", ("kde", "plasma")), ("gnome", ("gnome",)), ("cosmic", ("cosmic",)),
                       ("cinnamon", ("cinnamon", "x-cinnamon")), ("xfce", ("xfce",)), ("mate", ("mate",)),
                       ("budgie", ("budgie",)), ("lxqt", ("lxqt",)), ("deepin", ("deepin", "dde")),
                       ("hyprland", ("hyprland",)), ("niri", ("niri",)),
                       ("sway", ("sway",)), ("i3", ("i3",)), ("bspwm", ("bspwm",)), ("awesome", ("awesome",)),
                       ("qtile", ("qtile",))]:
        if any(n in cur for n in names):
            return key
    try:
        for line in Path("/etc/furros/settings.conf").read_text().splitlines():
            if line.startswith("DESKTOP="):
                return line.split("=", 1)[1].strip()
    except OSError:
        pass
    return "kde"


def ui_lang():
    try:
        for line in Path("/etc/furros/settings.conf").read_text().splitlines():
            if line.startswith("UI_LANG="):
                return line.split("=", 1)[1].strip()
    except OSError:
        pass
    lang = (os.environ.get("LANG") or "ru")[:2]
    return lang if lang in ("ru", "en", "pl", "es") else "en"


def terminal_cmd(cmd):
    """Open a terminal with the command typed in but not executed (the user presses Enter)."""
    script = (f"printf '\\e[38;2;255;140;190m🐾 Лапа вставила команду. Нажми Enter, чтобы выполнить, "
              f"или Ctrl+C, чтобы отменить.\\e[0m\\n'; "
              f"read -e -i {shlex_quote(cmd)} -p '$ ' c && eval \"$c\"; exec bash")
    for term, args in [("konsole", ["-e", "bash", "-c", script]), ("kitty", ["bash", "-c", script]),
                       ("alacritty", ["-e", "bash", "-c", script]), ("foot", ["bash", "-c", script]),
                       ("gnome-console", ["--", "bash", "-c", script]), ("kgx", ["--", "bash", "-c", script]),
                       ("gnome-terminal", ["--", "bash", "-c", script]), ("xfce4-terminal", ["-x", "bash", "-c", script]),
                       ("mate-terminal", ["-x", "bash", "-c", script]), ("qterminal", ["-e", "bash", "-c", script]),
                       ("deepin-terminal", ["-e", "bash", "-c", script]), ("terminology", ["-e", "bash", "-c", script]),
                       ("cosmic-term", ["-e", "bash", "-c", script]), ("xterm", ["-e", "bash", "-c", script])]:
        if shutil.which(term):
            subprocess.Popen([term] + args)
            return True
    return False


def shlex_quote(s):
    import shlex
    return shlex.quote(s)


def build_url(mode):
    q = {"lang": ui_lang(), "de": detect_desktop(), "assets": SHARE.as_uri()}
    if mode:
        q["mode"] = mode
    return (WEB / "index.html").as_uri() + "?" + urlencode(q)


def run_app(app, timer):
    interrupted = False

    def quit_on_interrupt(_signum, _frame):
        nonlocal interrupted
        interrupted = True
        app.quit()

    previous = signal.signal(signal.SIGINT, quit_on_interrupt)
    # Let Python handle terminal interrupts even when Qt has no pending GUI events.
    timer.timeout.connect(lambda: None)
    timer.start(200)
    try:
        result = app.exec()
        return 130 if interrupted else result
    finally:
        timer.stop()
        signal.signal(signal.SIGINT, previous)


def main():
    mode = "keys" if "--keys" in sys.argv else ("welcome" if "--welcome" in sys.argv else "")
    if "--browser" in sys.argv:
        return 0 if webbrowser.open(build_url(mode)) else 1
    try:
        from PySide6.QtCore import QTimer
        from PySide6.QtGui import QFont, QFontDatabase
        from PySide6.QtWidgets import QApplication
        from academy_native import School
    except ImportError:
        return 0 if webbrowser.open(build_url(mode)) else 1

    app = QApplication(sys.argv)
    app.setApplicationName("furros-academy")
    app.setDesktopFileName("furros-academy")
    bundled_font = SHARE.parent / "fonts" / "furros" / "Nunito.ttf"
    font_id = QFontDatabase.addApplicationFont(str(bundled_font))
    families = QFontDatabase.applicationFontFamilies(font_id)
    if families:
        app.setFont(QFont(families[0], 11))
    data = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    win = School(WEB, SHARE, data / "furros" / "school.json", ui_lang(), detect_desktop(), terminal_cmd, mode)
    win.show()
    if "--screenshot" in sys.argv:
        out = sys.argv[sys.argv.index("--screenshot") + 1]

        def screenshot():
            app.exit(0 if win.grab().save(out) else 1)

        QTimer.singleShot(100, screenshot)
    return run_app(app, QTimer(app))


if __name__ == "__main__":
    sys.exit(main())
