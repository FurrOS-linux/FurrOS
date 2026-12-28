import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

try:
    from PySide6.QtCore import QPoint, QSettings
    from PySide6.QtGui import QFont, QFontDatabase
    from PySide6.QtTest import QTest
    from PySide6.QtWidgets import QApplication, QPushButton
    import furros_downloader_gui as gui
    import furros_dl_boot as boot
    import furros_dl_nousb as nousb
    from furros_dl_boot_ui import BootGuide
    from furros_dl_nousb_ui import NoUsbDialog
    from furros_dl_localqa_ui import LocalWindow
    from furros_dl_localqa import LocalImage
except ImportError:
    QApplication = None


def wait(condition):
    for _ in range(160):
        if condition():
            return
        QTest.qWait(15)
    raise AssertionError("The wizard did not reach the expected state")


def exercise(expected_width, layout_cases):
    app = QApplication(["FurrOS layout test", "-platform", "offscreen:configfile=screen.json"])
    assert abs(app.primaryScreen().availableGeometry().width() - expected_width) <= 1
    QFontDatabase.addApplicationFont(str(gui.ASSETS / "Nunito.ttf"))
    app.setFont(QFont("Nunito", 11))
    app.setStyleSheet(gui.QSS)
    app.setQuitOnLastWindowClosed(False)
    args = SimpleNamespace(lang=None, no_intro=False, preview=True, combined=True, demo=False, repo="test",
                           tag=None, sha256=None)
    identity = LocalImage("furros-offline-1.0-beta.4.3.2.1-x86_64.iso", "c" * 64, 4_872_208_384)

    def verify_frame(widget, start):
        wait(lambda: widget.screen().availableGeometry().contains(widget.frameGeometry()))
        area = widget.screen().availableGeometry()
        assert widget.frameGeometry().width() <= area.width(), (start, area, widget.frameGeometry())

    def rendered(window, step, *a, keep_visible=False):
        window.show_page(step, *a)
        if step == "usb":
            usb = window.pages[step]
            wait(lambda: bool(usb.buttons) and not usb.scan.isRunning())
        QTest.qWait(35)
        frame = window.page_frames[step]
        page = window.pages[step]
        assert frame.horizontalScrollBar().maximum() <= 1, (
            step, frame.horizontalScrollBar().maximum(), frame.viewport().size(), page.minimumSizeHint(),
        )
        buttons = [button for button in page.findChildren(QPushButton) if button.isVisibleTo(page)]
        assert buttons, step
        for button in buttons:
            if not keep_visible:
                frame.ensureWidgetVisible(button, 0, 0)
                QApplication.processEvents()
            pos = button.mapTo(frame.viewport(), QPoint(0, 0))
            size = frame.viewport().size()
            assert 0 <= pos.x() and pos.x() + button.width() <= size.width() + 1, (step, button.text(), pos, size)
            assert 0 <= pos.y() and pos.y() + button.height() <= size.height() + 1, (step, button.text(), pos, size)
        return page

    with patch.object(gui, "WINDOWS", True), \
            patch.object(gui, "QSettings", return_value=QSettings("qa.ini", QSettings.IniFormat)), \
            patch.object(gui.core, "usb_disks", return_value=[
                {"path": "Disk 7", "model": "QA USB", "size": 8 << 30},
            ]) as usb_scan, \
            patch.object(boot, "detect_computer", return_value=boot.Computer(mode="uefi", secure_boot=False)), \
            patch.object(nousb, "probe", return_value=nousb.assess({}, identity.size)):
        for lang in layout_cases:
            window = gui.Window(args)
            window.find_build = lambda: None
            window.show()
            wait(lambda: window.current is not None)
            verify_frame(window, "language")
            rendered(window, "lang")
            window.choose_lang(lang)
            rendered(window, "intro", keep_visible=True)
            window.build = SimpleNamespace(title="FurrOS ISO · test", offline=True, has_offline=True,
                                           size=identity.size, pieces=[identity.name])
            window.pages["setup"].queue_scan = lambda: None
            setup = rendered(window, "setup")
            assert setup.channels.currentData() == "stable" and setup.channels.count() == 1
            window.arch_build = SimpleNamespace(title="v1.0-beta.4.6-rc2", offline=True,
                                                has_offline=True, size=identity.size, pieces=[identity.name])
            window.ubuntu_build = SimpleNamespace(title="v1.0-beta.4.6-rc2", offline=True, base="ubuntu",
                                                  offline_only=True, has_offline=True, size=3 << 30, pieces=["a"])
            for base in ("ubuntu", "arch"):
                setup.select_base(base)
                QTest.qWait(60)
                setup.build_found_tip(window.build)
                assert setup.card.height() >= setup.card.heightForWidth(setup.card.width())
                assert setup.bases.height() >= setup.bases.heightForWidth(setup.bases.width())
                for button in setup.base_buttons.values():
                    assert button.height() >= button.sizeHint().height()
                for decoration in (setup.lapa, setup.bubble):
                    if decoration.isVisible():
                        assert not decoration.geometry().intersects(setup.card.geometry())
                assert not window.page_frames["setup"].horizontalScrollBar().maximum()
            progress = rendered(window, "download")
            for stage in ("download", "join", "check", "write", "verify-usb"):
                progress.on_progress(stage, 50, 100, 1000)
                QApplication.processEvents()
                progress.next_tip()
                QApplication.processEvents()
                assert progress.scene.y() > progress.bar.geometry().bottom()
                assert progress.scene.y() > progress.stop.geometry().bottom()
                for actor in (progress.tip, progress.lapa, progress.pixie, progress.disc, progress.danyok):
                    assert actor.parentWidget() is progress.scene
                if progress.tip.isVisible():
                    assert progress.tip.y() >= 0
            window.iso = "C:/FurrOS/" + identity.name
            window.iso_sha256 = identity.sha256
            done = rendered(window, "done", keep_visible=expected_width >= 720)
            assert done.usb.isEnabled()
            done.usb.click()
            wait(lambda: bool(window.pages["usb"].buttons))
            assert window.pages["usb"].chosen is None and not window.pages["usb"].go.isEnabled()
            rendered(window, "usb")
            wait(lambda: not window.pages["usb"].scan.isRunning())
            rendered(window, "done", True, keep_visible=expected_width >= 720)
            rendered(window, "error", "Проверка экрана", "Screen test", True)
            parent = window
            guide = BootGuide(parent, lang, allow_power=False)
            guide.show()
            wait(lambda: guide.computer is not None)
            verify_frame(guide, "USB boot instructions")
            guide.read.click()
            guide.next.click()
            verify_frame(guide, "boot options")
            assert not guide.actions["firmware"].isEnabled()
            guide.close()
            no_usb = NoUsbDialog(parent, lang, identity.size)
            no_usb.show()
            wait(lambda: no_usb.worker is None)
            verify_frame(no_usb, "USB-free compatibility")
            assert no_usb.retry.isEnabled()
            no_usb.close()
            window.close()
            wait(lambda: not window.isVisible())
            QTest.qWait(180)

            args_local = SimpleNamespace(lang=lang, preview=True, demo=False, repo="local-qa")
            local = LocalWindow(args_local, identity)
            local.show()
            wait(lambda: local.current is not None and local.current is local.pages.get("local"))
            verify_frame(local, "Local QA")
            rendered(local, "local", keep_visible=True)
            rendered(local, "download")
            local.iso = "C:/FurrOS/" + identity.name
            local.iso_sha256 = identity.sha256
            local_done = rendered(local, "done", keep_visible=expected_width >= 720)
            assert local_done.usb.isEnabled()
            local_done.usb.click()
            wait(lambda: bool(local.pages["usb"].buttons))
            wait(lambda: not local.pages["usb"].scan.isRunning())
            local.close()
            wait(lambda: not local.isVisible())
        assert usb_scan.called


@unittest.skipIf(QApplication is None, "PySide6 is required for the Windows layout tests")
class WindowsLayoutTest(unittest.TestCase):
    def test_windows_work_areas_and_dpi(self):
        for width, height, dpi, language_codes in (
                (1024, 768, 96, "ru,de,en"),
                (1024, 708, 120, "ru,es,de"),
                (800, 552, 120, "ru,pl"),
                (1280, 800, 192, "ru"),
                (800, 552, 144, "es,de")):
            with self.subTest(width=width, height=height, dpi=dpi), tempfile.TemporaryDirectory() as tmp:
                cfg = {"screens": [{
                    "name": "qa", "x": 0, "y": 0, "width": width, "height": height,
                    "logicalDpi": dpi, "logicalBaseDpi": 96, "dpr": 1.0,
                }]}
                (Path(tmp) / "screen.json").write_text(json.dumps(cfg), encoding="utf-8")
                cmd = [sys.executable, __file__, "--exercise", str(round(width * 96 / dpi)), language_codes]
                env = dict(os.environ, QT_ENABLE_HIGHDPI_SCALING="1", QT_SCALE_FACTOR="1")
                env.pop("QT_SCREEN_SCALE_FACTORS", None)
                run = subprocess.run(cmd, cwd=tmp, env=env, encoding="utf-8", capture_output=True, timeout=30)
                self.assertEqual(run.returncode, 0, "\n".join((run.stdout, run.stderr)))


if __name__ == "__main__":
    if "--exercise" in sys.argv:
        exercise(int(sys.argv[2]), sys.argv[3].split(","))
    else:
        unittest.main()
