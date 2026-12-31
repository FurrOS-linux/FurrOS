"""Navigation and disk advice on small machines and temporary boots."""
from importlib.util import find_spec
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(os.name == "posix" and find_spec("PySide6"), "requires Qt")
class WelcomeScreen(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        paths = sys.path[:]
        try:
            sys.path[:0] = [str(ROOT / "src/academy"), str(ROOT / "src")]
            from PySide6.QtWidgets import QApplication
            import furros_welcome
            import furros_lapa
        finally:
            sys.path[:] = paths
        cls.welcome = furros_welcome
        cls.lapa = furros_lapa
        cls.app = QApplication.instance() or QApplication([])

    def setUp(self):
        self.enterContext(patch.object(self.welcome, "SHARE", ROOT / "profile/airootfs/usr/share/furros"))

    def test_enter_and_arrows(self):
        from PySide6.QtCore import Qt
        from PySide6.QtTest import QTest
        from PySide6.QtWidgets import QPushButton

        w = self.welcome.Welcome("en")
        self.addCleanup(w.close)
        w.show()
        w.activateWindow()
        self.app.processEvents()
        self.assertIs(w.focusWidget(), w.next)
        for key, index in [(Qt.Key_Return, 1), (Qt.Key_Left, 0), (Qt.Key_Right, 1)]:
            QTest.keyClick(w.next, key)
            self.assertTrue(w.isVisible())
            self.assertEqual(w.stack.currentIndex(), index)
        skip = w.findChild(QPushButton, "skip")
        skip.setFocus()
        QTest.keyClick(skip, Qt.Key_Return)
        self.assertFalse(w.isVisible())
        self.assertEqual(w.result(), 0)

    def test_resolution_change(self):
        from PySide6.QtCore import QPoint, QRect
        from PySide6.QtWidgets import QPushButton

        self.enterContext(patch.object(self.welcome, "setup_available", return_value=True))
        self.enterContext(patch.object(self.welcome, "UPDATE_CENTER", sys.executable))
        self.enterContext(patch.object(sys, "argv", ["furros-welcome", "--all"]))
        bounds = QRect(0, 0, 640, 444)
        for lang in self.welcome.T:
            with self.subTest(lang=lang):
                w = self.welcome.Welcome(lang)
                self.addCleanup(w.close)
                w.show()
                w.go(1)
                w.move(810, 450)
                w.fit_screen(bounds)
                self.app.processEvents()
                self.assertEqual(w.stack.currentIndex(), 1)
                self.assertTrue(bounds.contains(w.frameGeometry()))
                for page in range(w.stack.count()):
                    w.go(page)
                    self.app.processEvents()
                    self.assertEqual(w.stack.currentWidget().horizontalScrollBar().maximum(), 0)
                    nav = [w.next, w.findChild(QPushButton, "skip")]
                    if page:
                        nav.append(w.back)
                    for button in nav:
                        self.assertTrue(button.isVisible())
                        pos = button.mapToGlobal(QPoint(0, 0))
                        self.assertTrue(bounds.contains(QRect(pos, button.size())), button.text())
                w.close()

    def test_snapshot_and_real_root(self):
        with patch.object(Path, "read_text", return_value="rw systemd.volatile=overlay quiet"):
            self.assertEqual(self.lapa.root_mode(), "snapshot")
        for fs, mode in [("overlay", "temporary"), ("tmpfs", "temporary"), ("btrfs", "installed"), ("ext4", "installed")]:
            line = f"1 0 0:1 / / rw - {fs} none rw"
            with patch.object(Path, "read_text", side_effect=["root=UUID=abc", line]):
                self.assertEqual(self.lapa.root_mode(), mode)
        with patch.object(Path, "read_text", side_effect=OSError):
            self.assertEqual(self.lapa.root_mode(), "unknown")

    def test_advice_matches_the_root(self):
        module = self.lapa
        with patch.object(module.ach, "check", return_value=[]), patch.object(module.shutil, "disk_usage") as usage:
            for lang, words in module.T.items():
                with self.subTest(lang=lang):
                    usage.reset_mock()
                    tray = Mock(t=words, last_disk=0, root_mode="snapshot")
                    module.Lapa.check(tray)
                    module.Lapa.check(tray)
                    tray.say.assert_called_once_with(words["snapshot_t"], words["snapshot"])
                    usage.assert_not_called()
                    tray.root_mode = "installed"
                    tray.last_disk = 0
                    tray.say.reset_mock()
                    usage.side_effect = [OSError(), Mock(free=2**34, total=2**35), Mock(free=2**30, total=2**35)]
                    module.Lapa.check(tray)
                    module.Lapa.check(tray)
                    tray.say.assert_not_called()
                    module.Lapa.check(tray)
                    tray.say.assert_called_once_with(words["disk_t"], words["disk"].format("1.0"))
                    self.assertNotIn("pacman", words["disk"])
