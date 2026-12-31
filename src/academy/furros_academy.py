#!/usr/bin/env python3
"""Lapa's School (furros-academy): the FurrOS tutorial app. The desktop lesson reader."""
import json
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
sys.path.insert(0, str(HERE.parent))
from furros_language import ui_lang  # noqa: E402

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


def fit_screen(window, width, height):
    screen = window.screen()
    if screen:
        area = screen.availableGeometry()
        width = min(width, max(320, area.width() - 24))
        height = min(height, max(240, area.height() - 52))
    window.resize(width, height)


def has_310m(root=Path("/")):
    try:
        for card in (root / "sys/bus/pci/devices").iterdir():
            try:
                if ((card / "class").read_text().strip().startswith("0x03")
                        and (card / "vendor").read_text().strip() == "0x10de"
                        and (card / "device").read_text().strip() in {"0x0a70", "0x0a72", "0x0a75"}):
                    return True
            except OSError:
                continue
    except OSError:
        pass
    return False


def needs_native_reader(root=Path("/")):
    """Choose the Qt reader before Chromium tries to create its sandbox."""
    if not LINUX:
        return False
    # Keep both Live desktops light enough to run alongside the installer.
    if (root / "run/archiso").is_dir() or (root / "usr/share/furros/ubuntu-live").is_file():
        return True
    try:
        boot = (root / "proc/cmdline").read_text().split()
        if "nomodeset" in boot or "furros.live=safe" in boot:
            return True
    except OSError:
        pass
    # On a restricted desktop WebEngine can abort the entire Python process
    # before it emits a page failure. Do not relax the host's sandbox policy.
    for setting, restricted in (
        ("kernel/apparmor_restrict_unprivileged_userns", "1"),
        ("kernel/unprivileged_userns_clone", "0"),
        ("user/max_user_namespaces", "0"),
    ):
        try:
            if (root / "proc/sys" / setting).read_text(encoding="ascii").strip() == restricted:
                return True
        except FileNotFoundError:
            continue
        except OSError:
            return True
    return False


def main():
    mode = "keys" if "--keys" in sys.argv else ("welcome" if "--welcome" in sys.argv else "")
    url = build_url(mode)
    if "--browser" in sys.argv:
        return 0 if webbrowser.open(url) else 1
    progress_path = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "furros" / "school.json"
    from PySide6.QtCore import QTimer
    from PySide6.QtWidgets import QApplication

    def native_window():
        from academy_native import School
        school = School(WEB, SHARE, progress_path, ui_lang(), detect_desktop(), terminal_cmd, mode)
        fit_screen(school, 1130, 770)
        school.show()
        return school

    def run_native():
        app = QApplication(sys.argv)
        app.setApplicationName("furros-academy")
        app.setDesktopFileName("furros-academy")
        school = native_window()
        if "--screenshot" in sys.argv:
            path = sys.argv[sys.argv.index("--screenshot") + 1]
            QTimer.singleShot(500, lambda: app.exit(0 if school.grab().save(path) else 1))
        return run_app(app, QTimer(app))

    if "--native" in sys.argv or needs_native_reader() or (LINUX and os.geteuid() == 0):
        return run_native()
    flags = os.environ.get("QTWEBENGINE_CHROMIUM_FLAGS", "")
    if LINUX and "--disable-gpu" not in flags.split() and has_310m():
        os.environ["QTWEBENGINE_CHROMIUM_FLAGS"] = (flags + " --disable-gpu").strip()
    try:
        from PySide6.QtCore import QIODevice, QObject, QSaveFile, QUrl, Slot
        from PySide6.QtGui import QIcon, QGuiApplication, QDesktopServices
        from PySide6.QtWebChannel import QWebChannel
        from PySide6.QtWebEngineCore import QWebEngineProfile, QWebEngineSettings, QWebEnginePage, QWebEngineScript
        from PySide6.QtWebEngineWidgets import QWebEngineView
        from PySide6.QtWidgets import QMainWindow
    except ImportError as error:
        print(f"furros-academy: using the Qt reader ({error})", file=sys.stderr)
        return run_native()

    class Bridge(QObject):
        @Slot(str)
        def runInTerminal(self, cmd):
            terminal_cmd(cmd)

        @Slot(str)
        def saveProgress(self, state):
            try:
                progress_path.parent.mkdir(parents=True, exist_ok=True)
                out = QSaveFile(str(progress_path))
                if out.open(QIODevice.OpenModeFlag.WriteOnly):
                    out.write(state.encode("utf-8"))
                    out.commit()
            except OSError:
                pass

        @Slot(str)
        def copy(self, text):
            QGuiApplication.clipboard().setText(text)

    class Page(QWebEnginePage):
        # web links open in the normal browser: inside the school there is no back button
        def acceptNavigationRequest(self, url, nav_type, is_main_frame):
            if (is_main_frame and nav_type == QWebEnginePage.NavigationType.NavigationTypeLinkClicked
                    and url.scheme() in ("http", "https", "mailto")):
                QDesktopServices.openUrl(url)
            return (is_main_frame and url.isLocalFile()
                    and Path(url.toLocalFile()).resolve() == (WEB / "index.html").resolve())

        def createWindow(self, _type):
            return None

    app = QApplication(sys.argv)
    app.setApplicationName("furros-academy")
    app.setDesktopFileName("furros-academy")
    data = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "furros-academy"
    data.mkdir(parents=True, exist_ok=True)
    profile = QWebEngineProfile("furros-academy", app)
    profile.setPersistentStoragePath(str(data))
    s = profile.settings()
    s.setAttribute(QWebEngineSettings.LocalContentCanAccessFileUrls, True)
    s.setAttribute(QWebEngineSettings.LocalContentCanAccessRemoteUrls, False)
    s.setAttribute(QWebEngineSettings.JavascriptCanAccessClipboard, False)

    win = QMainWindow()
    win.setWindowTitle("Школа Лапы · FurrOS")
    win.setWindowIcon(QIcon(str(SHARE / "furros-logo.png")))
    fit_screen(win, 1280, 860)
    view = QWebEngineView()
    page = Page(profile, view)
    view.setPage(page)
    try:
        saved = json.loads(progress_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        saved = None
    if isinstance(saved, dict):
        progress_script = QWebEngineScript()
        progress_script.setInjectionPoint(QWebEngineScript.InjectionPoint.DocumentCreation)
        progress_script.setWorldId(QWebEngineScript.ScriptWorldId.MainWorld.value)
        progress_script.setSourceCode("window.furrosSavedProgress = JSON.parse(" + json.dumps(json.dumps(saved)) + ")")
        page.scripts().insert(progress_script)
    channel = QWebChannel(page)
    bridge = Bridge()
    channel.registerObject("furros", bridge)
    page.setWebChannel(channel)
    page.titleChanged.connect(lambda t: win.setWindowTitle(f"{t} · FurrOS"))
    win.setCentralWidget(view)
    win.show()

    if "--screenshot" in sys.argv:
        out = sys.argv[sys.argv.index("--screenshot") + 1]

        def shot():
            app.exit(0 if view.grab().save(out) else 1)

        def after_load(ok):
            if ok:
                QTimer.singleShot(1800, shot)
            else:
                app.exit(1)

        page.loadFinished.connect(after_load)
    else:
        # A failed renderer must not strand the student at a blank window.
        # Both readers share the same progress file and practice exercises.
        fallback = None
        loaded = False

        def recover_reader():
            nonlocal fallback
            if fallback is None and win.isVisible():
                fallback = native_window()
                win.close()

        startup = QTimer(win)
        startup.setSingleShot(True)
        startup.timeout.connect(recover_reader)
        startup.start(15000)

        def on_load(ok):
            nonlocal loaded
            startup.stop()
            if ok:
                loaded = True
            elif not loaded:
                QTimer.singleShot(0, recover_reader)

        def on_exit(status, _code):
            if status != QWebEnginePage.RenderProcessTerminationStatus.NormalTerminationStatus:
                QTimer.singleShot(0, recover_reader)

        page.loadFinished.connect(on_load)
        page.renderProcessTerminated.connect(on_exit)
    view.setUrl(QUrl(url))
    return run_app(app, QTimer(app))


if __name__ == "__main__":
    sys.exit(main())
