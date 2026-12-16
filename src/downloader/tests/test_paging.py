from dataclasses import replace
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_paging as paging
import furros_dl_space as space

G = 1 << 30
C = "11111111-2222-3333-4444-555555555555"
PLAN = space.Layout(0, C, C, 953*G, 909*G, 680*G, 0, 1 << 20,
                    ((1 << 20, 953*G, C),), 953*G+(2 << 20))
AUTO = r"?:\pagefile.sys"
ACTIVE = dict(names=[r"C:\pagefile.sys"], temporary=False, mib=20030,
              boot="1", ram=16*G, auto=True)


class PagingTests(unittest.TestCase):
    def test_live_request_can_exceed_online_limit_without_changing_windows(self):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PySide6.QtWidgets import QApplication, QCheckBox, QSpinBox, QPushButton, QMessageBox
        from PySide6.QtCore import QTimer
        app = QApplication.instance() or QApplication([])
        def action():
            dialog = app.activeModalWidget()
            dialog.findChild(QSpinBox).setValue(500)
            dialog.findChild(QCheckBox).setChecked(True)
            dialog.findChildren(QPushButton)[0].click()
            if dialog.isVisible():
                dialog.reject()
        QTimer.singleShot(0, action)
        with patch.object(QMessageBox, "question", return_value=QMessageBox.Yes), patch.object(space, "run") as run:
            self.assertEqual(space.choose(PLAN, 5*G, "ru", offline=True), 500)
            run.assert_not_called()
        with self.assertRaises(ValueError):
            PLAN.shrink_script(500)

    def test_live_request_is_bound_to_matching_template(self):
        import furros_dl_live as live
        import hashlib
        header = live.MARKER + b" furros_keep_windows=$fid\nexit\n" + b" "*54
        with (patch.object(live, "HEADER") as template,
              patch.object(live, "HEADER_SHA", hashlib.sha256(header).hexdigest())):
            template.read_bytes.return_value = header
            with self.assertRaises(ValueError):
                live.live_efi(None, C, 317)
            with patch.object(live, "RAM_RESIZE", True):
                result = live.live_efi(None, C, 317)
                self.assertEqual(len(result), len(header))
                self.assertIn(b" furros_resize_gib=317 furros.live=safe\n", result)
                for bad in (True, -3, 10, 10000000, "32 x"):
                    with self.assertRaises(ValueError):
                        live.live_efi(None, C, bad)

    def test_auto_and_custom(self):
        paging.eligible(AUTO, ACTIVE)
        paging.eligible(r"C:\pagefile.sys 4096 8192", dict(ACTIVE, auto=False))
        for value in ("", "x", r"D:\pagefile.sys", AUTO+"'", AUTO+";exit"):
            with self.assertRaises(ValueError):
                paging.arm_script(value)
        for override in (dict(temporary=True), dict(names=[]), dict(names=ACTIVE["names"]*2),
                         dict(auto=False), dict(ram=2*G)):
            with self.assertRaises(ValueError):
                paging.eligible(AUTO, dict(ACTIVE, **override))

    def test_request_is_not_resize_permission(self):
        self.assertEqual(PLAN.limit(5*G), 44)
        self.assertEqual(PLAN.request_limit(5*G), 655)
        for amount in (59, 317, 501):
            with self.assertRaises(ValueError):
                PLAN.shrink_script(amount)
            new = replace(PLAN, minimum=300*G)
            data = dict(disk=paging.identity(PLAN), size=5*G, boot="1", original=AUTO,
                        amount=amount, reserve=20*G)
            status = dict(names=[], boot="2")
            self.assertEqual(paging.resume_check(data, new, 5*G, status, AUTO), (amount, 20*G))
            self.assertIn(f"$newSize={new.size-amount*G}", new.shrink_script(amount, 20*G))
            for bad in (dict(boot="2"), dict(original="different"), dict(disk="changed"), dict(size=3)):
                with self.assertRaises(ValueError):
                    paging.resume_check(dict(data, **bad), new, 5*G, status, AUTO)
            with self.assertRaises(ValueError):
                paging.resume_check(data, new, 5*G, dict(ACTIVE, boot="2"), AUTO)
        with self.assertRaises(ValueError):
            replace(PLAN, minimum=240*G).shrink_script(650, 20*G)

    def test_recovery_precedes_disable(self):
        script = paging.arm_script(AUTO)
        disable = script.index("$mm.SetValue('PagingFiles',[string[]]@()")
        self.assertLess(script.index("Register-ScheduledTask"), disable)
        self.assertLess(script.index("$mm.SetValue($key"), disable)
        self.assertNotIn("Resize-Partition", script)
        self.assertNotIn("powercfg", script)
        self.assertIn("AllowStartIfOnBatteries", script)
        self.assertIn("if (!$now.Count)", paging.RESTORE)

    def test_cancel_requires_verified_recovery(self):
        with patch.object(space, "run"), patch.object(paging, "once"), patch.object(paging, "forget") as forget:
            with patch.object(paging, "settings", return_value="other"):
                self.assertEqual(paging.cancel_request(dict(original=AUTO)), 2)
                forget.assert_not_called()
            with patch.object(paging, "settings", return_value=AUTO):
                self.assertEqual(paging.cancel_request(dict(original=AUTO)), 0)
                forget.assert_called_once()

    def test_interactive_request_and_recheck(self):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PySide6.QtWidgets import QApplication, QCheckBox, QSpinBox, QPushButton, QMessageBox
        from PySide6.QtCore import QTimer
        app = QApplication.instance() or QApplication([])
        for plan, requested, expected in ((PLAN, None, 317), (PLAN, 317, None),
                                          (replace(PLAN, minimum=350*G), 317, 317)):
            states = []
            def action():
                w = app.activeModalWidget()
                box = w.findChild(QSpinBox)
                if requested is None:
                    box.setValue(317)
                w.findChild(QCheckBox).setChecked(True)
                go = w.findChildren(QPushButton)[0]
                states.append((box.value(), go.isEnabled()))
                if expected is None or not go.isEnabled():
                    w.reject()
                else:
                    go.click()
            QTimer.singleShot(0, action)
            with patch.object(QMessageBox, "question", return_value=QMessageBox.Yes) as confirm:
                self.assertEqual(space.choose(plan, 5*G, "ru", requested, requested is None), expected)
                self.assertEqual(states, [(317, expected is not None)])
                self.assertEqual(confirm.called, requested is not None and expected is not None)

    def test_explicit_opt_in_and_failed_task_registration(self):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PySide6.QtWidgets import QApplication, QMessageBox
        app = QApplication.instance() or QApplication([])
        self.assertIsNotNone(app)
        with (patch.object(paging, "settings", return_value=AUTO),
              patch.object(paging, "probe", return_value=ACTIVE),
              patch.object(paging, "pending", return_value=None),
              patch.object(space, "inspect", return_value=PLAN),
              patch.object(space, "pagefile_limit", return_value=True),
              patch.object(paging, "save_request") as save,
              patch.object(paging, "once") as once,
              patch.object(paging, "forget") as forget,
              patch.object(space, "run") as run,
              patch.object(QMessageBox, "critical"),
              patch.object(QMessageBox, "question", return_value=QMessageBox.No) as confirm):
            args = PLAN, "test.iso", 5*G, 317, "ru"
            self.assertEqual(paging.start(*args), 1223)
            save.assert_not_called()
            run.assert_not_called()
            confirm.return_value = QMessageBox.Yes
            run.side_effect = OSError("Scheduler unavailable")
            self.assertEqual(paging.start(*args), 2)
            once.assert_called_with(False)
            forget.assert_called_once()
            run.side_effect = None
            self.assertEqual(paging.start(*args), paging.RESTART)
            request = save.call_args.args[0]
            self.assertEqual(request["amount"], 317)
            self.assertEqual(request["reserve"], 20030 << 20)
            self.assertEqual(request["original"], AUTO)
            once.assert_called_with(True)
