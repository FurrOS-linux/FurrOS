"""First-login ordering and explicit consent to start Lapa's School."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
LOGIN = ROOT / "profile/airootfs/usr/local/bin/furros-firstrun"
ACADEMY = ROOT / "src/academy"


@unittest.skipUnless(os.name == "posix", "uses bash")
class FirstRun(unittest.TestCase):
    def simulate(self, desktop, closed=False):
        code = LOGIN.read_text().split("show_welcome() {", 1)[1]
        code = "show_welcome() {" + code.split("\n}\n", 1)[0] + "\n}\n"
        with tempfile.TemporaryDirectory() as tmp:
            # One desktop wizard, two attempts to open the tour.
            fixtures = """
state=$HOME
count=0
sleep() { :; }
pgrep() {
    [[ $* == *cosmic-initial-setup* ]] || exit 5
    (( ++count <= 2 ))
}
q() { :; }
furros-welcome() { echo "opened after $count"; }
"""
            env = dict(PATH="/usr/bin:/bin", HOME=tmp, profile=desktop)
            if closed:
                env["WAYLAND_DISPLAY"] = tmp + "/closed"
            p = subprocess.run(["bash", "-c", fixtures + code + "show_welcome; show_welcome"],
                               env=env, text=True, capture_output=True, timeout=5)
            self.assertEqual(p.returncode, 0, p.stderr)
            return p.stdout.splitlines(), (Path(tmp) / "academy-shown").exists()

    def test_waits_until_cosmic_setup_closes(self):
        self.assertEqual(self.simulate("cosmic"), (["opened after 3"], True))

    def test_unrelated_desktop_does_not_wait(self):
        self.assertEqual(self.simulate("xfce"), (["opened after 0"], True))

    def test_lost_display_does_not_consume_first_login(self):
        self.assertEqual(self.simulate("cosmic", closed=True), ([], False))


DIALOG = """
import sys
from unittest.mock import patch
import furros_welcome as w

action = sys.argv.pop()
if action == 'disabled':
    sys.argv.append('--no-school')
show = w.Welcome.show
def drive(dialog):
    show(dialog)
    def click():
        if action == 'skip':
            dialog.findChild(w.QPushButton, 'skip').click()
        elif action == 'close':
            dialog.close()
        else:
            dialog.go(dialog.stack.count() - 1)
            dialog.next.click()
    w.QTimer.singleShot(0, click)

with patch.object(w.Welcome, 'show', drive), patch.object(w.shutil, 'which', return_value='/usr/bin/true'), \
     patch.object(w.subprocess, 'Popen') as launch:
    w.main()
    calls = [c.args[0] for c in launch.call_args_list if c.args and isinstance(c.args[0], list)
             and c.args[0][:1] == ['furros-academy']]
    expected = [['furros-academy', '--welcome']] if action == 'open' else []
    assert calls == expected, (action, calls)
"""


@unittest.skipUnless(os.name == "posix" and importlib.util.find_spec("PySide6"), "requires Qt")
class WelcomeDialog(unittest.TestCase):
    def test_only_the_final_action_launches_school(self):
        with tempfile.TemporaryDirectory() as tmp:
            for action in ("skip", "close", "open", "disabled"):
                with self.subTest(action=action):
                    proc = subprocess.run(
                        [sys.executable, "-B", "-c", DIALOG, action], cwd=ACADEMY,
                        env=dict(PATH="/usr/bin:/bin", HOME=tmp, QT_QPA_PLATFORM="offscreen", LANG="C.UTF-8"),
                        timeout=25, text=True, capture_output=True,
                    )
                    self.assertEqual(proc.returncode, 0, proc.stderr[-1000:])
