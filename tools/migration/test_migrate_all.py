import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import migrate_all as m


class Routes(unittest.TestCase):
    def test_original_beta_identity_uses_legacy_even_with_a_stock_updater(self):
        # Beta 1 through 4 share the same furros-brand script. The beta
        # number isn't present in os-release on those installations.
        identity = ('NAME="FurrOS"\nPRETTY_NAME="FurrOS 1.0"\nID=furros\nID_LIKE=arch\n'
                    'VERSION="1.0"\nVERSION_ID=1.0\nBUILD_ID=rolling\n')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            release = root / "os-release"
            with patch.multiple(m, STATE=root, JOURNAL=root / "4.3", OS_RELEASE=release):
                for value in ("rolling", '"rolling"'):
                    release.write_text(identity.replace("rolling", value))
                    self.assertEqual(m.detect(), "legacy")
                for invalid in ("", "untested", "rolling-beta"):
                    release.write_text(identity.replace("rolling", invalid))
                    with self.assertRaises(SystemExit):
                        m.detect()
                release.write_text(identity.replace("ID=furros", "ID=arch"))
                with self.assertRaises(SystemExit):
                    m.detect()

    def test_packaged_early_versions_prefer_native_without_skipping_incomplete_steps(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            journal = root / "4.3"
            for name, value in [("JOURNAL", journal), ("STATE", root), ("OS_RELEASE", root / "os-release")]:
                self.enterContext(patch.object(m, name, value))
            channel = {"release": lambda value: value, "early_native": lambda _: True}
            probe = self.enterContext(patch.object(m.runpy, "run_path", return_value=channel))
            for v in ("4.2", "4.3.2", "4.3"):
                m.OS_RELEASE.write_text(f"ID=furros\nID_LIKE=arch\nVERSION_ID=1.0-beta.{v}")
                self.assertEqual(m.detect(), "arch")
            probe.reset_mock()
            journal.mkdir()
            self.assertEqual(m.detect(), "legacy")
            probe.assert_not_called()
            (journal / "guided-complete").write_text("4.3")
            (root / "4.2").mkdir()
            (root / "4.2" / "legacy-boot").write_text("partial")
            with self.assertRaisesRegex(SystemExit, "4.2"):
                m.detect()
            probe.assert_not_called()

    def test_legacy_failure(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(m, "LOGS", Path(tmp)):
            (m.LOGS / "migration-old.log").write_text("ERROR Migration stopped\nold failure")

            def fail(*args, **kwargs):
                (m.LOGS / "migration-current.log").write_text(
                    "ERROR Migration stopped\nTraceback\nMigrationError: Wrong kernel\n")
                raise subprocess.CalledProcessError(1, "legacy.sh")

            with patch.object(subprocess, "run", side_effect=fail), self.assertRaises(SystemExit) as ex:
                m.execute(["legacy.sh"], "legacy", "4.3")
            self.assertIn("Wrong kernel", str(ex.exception))
            self.assertIn("migration-current.log", str(ex.exception))
            with patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "bash")), \
                    self.assertRaises(SystemExit) as ex:
                m.execute(["legacy.sh"], "legacy", "4.3")
            self.assertNotIn("Wrong kernel", str(ex.exception))
            self.assertNotIn("old failure", str(ex.exception))

    def test_routes(self):
        for v in ("1", "2", "3", "4", "1.0", "2.0", "3.0", "4.0", "4.1", "4.2", "4.3", "4.3.2", "4.3.2.1", "4.5"):
            release = f'ID=furros\nVERSION_ID="1.0-beta.{v}"'
            expected = {"4.3": "r4", "4.3.2": "r4", "4.3.2.1": "arch", "4.5": "arch"}
            self.assertEqual(m.stage(release, False, False, False), expected.get(v, "legacy"))
        self.assertEqual(m.stage("ID=furros\nVERSION_ID=1.0-beta.4.3", True, False, False), "legacy")
        self.assertEqual(m.stage("ID=arch", True, False, False), "legacy")
        for retry, expected in ((False, "done"), (True, "arch")):
            self.assertEqual(m.stage("ID=furros\nVERSION_ID=1.0-beta.4.6", True, True, retry), expected)
        ubuntu = 'ID=furros\nID_LIKE="ubuntu debian"\nVERSION_ID="26.04"\nVERSION_CODENAME=resolute'
        self.assertEqual(m.stage(ubuntu, False, False, False), "ubuntu")
        self.assertEqual(m.stage(ubuntu + "\nFURROS_VERSION=1.0-beta.4.6", False, False, False), "done")
        for version in ("1.0-beta.4.7", "1.0-beta.5.0", "1.0", "", "1.0-beta.4.30"):
            with self.assertRaises(SystemExit):
                m.stage("ID=furros\nVERSION_ID=" + version, False, False, False)
        for os_id in ("ubuntu", "arch", ""):
            with self.assertRaises(SystemExit):
                m.stage("ID=" + os_id, False, False, False)

    def test_cancellation_does_not_request_a_reboot(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            boot = root / "boot"
            boot.write_text("first")
            script = root / "legacy.sh"
            script.write_bytes(b"fixture")
            with (patch.multiple(m, STATE=root, HERE=root, BOOT=boot, GUARD=root / "guard",
                                 PREVIOUS_GUARD=root / "previous", LEGACY_HASH=m.hashlib.sha256(b"fixture").hexdigest()),
                  patch.object(m, "detect", return_value="legacy"),
                  patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(21, "legacy.sh")),
                  self.assertRaises(SystemExit) as ex):
                m.run(False)
            self.assertEqual(ex.exception.code, 0)
            self.assertFalse((root / "guard").exists())

    def test_reboots(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            boot = root / "boot"
            guard = root / "guard"
            with (patch.multiple(m, STATE=root, BOOT=boot, GUARD=guard),
                  patch.object(m, "detect") as detect, patch.object(subprocess, "run") as call):
                boot.write_text("first")
                detect.return_value = "r4"
                m.run(True)
                self.assertEqual(call.call_args.args[0][-1], "--check")
                self.assertFalse(guard.exists())
                call.side_effect = subprocess.CalledProcessError(1, "failed")
                with self.assertRaises(subprocess.CalledProcessError):
                    m.run(False)
                self.assertFalse(guard.exists())
                call.side_effect = None
                m.run(False)
                detect.return_value = "arch"
                with self.assertRaises(SystemExit):
                    m.run(False)
                boot.write_text("second")
                m.run(False)
                self.assertTrue(call.call_args.args[0][-2].endswith("channel_46.py"))
                self.assertEqual(call.call_args.args[0][-1], "arch")
                self.assertFalse((root / "preview-46-running").exists())
                detect.return_value = "done"
                m.run(False)
                self.assertEqual(call.call_count, 4)


if __name__ == "__main__":
    unittest.main()
