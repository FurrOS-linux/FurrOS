import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


class AcademyAchievements(unittest.TestCase):
    def setUp(self):
        project = Path(__file__).resolve().parents[1]
        source = project / "src/academy/furros_achievements.py"
        spec = importlib.util.spec_from_file_location("achievements", source)
        self.ach = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.ach)
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        data = Path(temp.name)
        self.ach.DATA = data
        self.ach.STORE = data / "test.json"
        self.ach.SCHOOL = data / "school.json"
        self.ach.APT_HISTORY = data / "history.log"
        self.ach.PACMAN_LOG = data / "pacman.log"
        self.ach.APT_BASE = True
        self.ach._history_len = lambda: 25
        uid = patch.object(self.ach.os, "getuid", return_value=1000, create=True)
        uid.start()
        self.addCleanup(uid.stop)

    def history(self, text):
        self.ach.APT_HISTORY.write_text(text, encoding="utf-8")

    def test_only_completed_transactions_by_this_user(self):
        self.history("""Start-Date: 2026-01-02  05:45:50
Commandline: apt-get install -y foo
Install: foo
End-Date: 2026-01-02  05:46:50
Start-Date: 2026-01-02  05:47:50
Commandline: apt upgrade
Requested-By: other (1001)
Upgrade: bar
End-Date: 2026-01-02  05:47:53
Start-Date: 2026-01-02  05:48:50
Commandline: apt-get full-upgrade
Requested-By: me (1000)
Upgrade: bar
Error: failed to configure
End-Date: 2026-01-02  05:48:55
Start-Date: 2026-01-02  05:49:50
Commandline: apt install foo
Install: foo
Requested-By: me (1000)
""")
        self.assertEqual(self.ach._apt_marks(1000), (0, 0))

    def test_switch_and_log_rotation_keep_progress(self):
        self.ach.save({"_base": {"since": 42, "hist": 12, "up": 0, "inst": 0}, "school1": 47})
        install = """Start-Date: 2026-02-01  09:00:00
Commandline: /usr/bin/apt install example
Requested-By: me (1000)
Install: example
End-Date: 2026-02-01  09:01:00
"""
        self.history(install)
        self.ach.check()
        state = self.ach.load()
        self.assertNotIn("install", state)
        self.assertEqual((state["_base"]["since"], state["_base"]["hist"], state["school1"]), (42, 12, 47))
        self.history(install.replace("02-01", "03-01"))
        self.assertIn("install", self.ach.check())
        self.history("""Start-Date: 2026-03-02  09:00:00
Commandline: apt-get --no-download full-upgrade
Requested-By: me (1000)
Upgrade: foo
End-Date: 2026-03-02  09:01:00
""")
        self.assertIn("update", self.ach.check())
        self.assertNotIn("update", self.ach.check())
        for language in ("ru", "en", "es", "pl"):
            self.assertIn("APT", self.ach.text("install", language)[2])

    def test_advanced_chapters_do_not_complete_the_first_level(self):
        import json
        done = {f"extra-{n}": True for n in range(14)}
        self.ach.SCHOOL.write_text(json.dumps({"done": done}))
        self.assertEqual(self.ach._school_done(), 0)
        done.update(dict.fromkeys(self.ach.LAPA_LESSONS, True))
        self.ach.SCHOOL.write_text(json.dumps({"done": done}))
        self.assertEqual(self.ach._school_done(), 14)

    def test_arch_keeps_pacman(self):
        self.ach.APT_BASE = False
        self.ach.check()
        self.ach.PACMAN_LOG.write_text("[PACMAN] Running 'pacman -Syu'\n[PACMAN] Running 'pacman -S gimp'\n")
        self.assertTrue({"install", "update"}.issubset(self.ach.check()))
        self.assertIn("pacman", self.ach.text("install", "ru")[2])
