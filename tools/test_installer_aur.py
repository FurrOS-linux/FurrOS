import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
import backend
import furros_installer as installer


class OptionalAurTests(unittest.TestCase):
    def setUp(self):
        self.ids = ["bypass-zapret2", "bypass-tgwsproxy"]

    def test_switching_install_mode_resets_opt_ins(self):
        app = installer.QApplication.instance() or installer.QApplication([])
        host = SimpleNamespace(plan=dict(offline=False, desktop="xfce", filesystem="ext4"))
        page = installer.AppsPage(host)
        for offline in (False, True, False):
            host.plan["offline"] = offline
            page.enter()
            for cb, bundle, _ in page.checks:
                if bundle["id"] in self.ids:
                    self.assertFalse(cb.isChecked())
                    cb.setChecked(True)
            selected = host.plan["live_apps" if offline else "apps"]
            self.assertTrue(set(self.ids).issubset(selected))
            self.assertNotIn("snapshots", selected)
            if offline:
                self.assertEqual(host.plan["apps"], [])
                self.assertEqual(selected, self.ids)
        page.close()
        app.processEvents()

    def test_live_selection(self):
        plan = dict(mode="whole", disk="/dev/vda", offline=True, desktop="xfce", username="tester",
                    password="test-passphrase", apps=[], live_apps=self.ids)
        with patch.object(backend, "DRY", True):
            backend.validate_plan(plan)
            with self.assertRaises(backend.InstallError):
                backend.validate_plan(dict(plan, live_apps=["unlisted-package"]))

    def test_no_selection_is_a_noop(self):
        with patch.object(backend, "run") as run:
            backend.bypass_setup({"apps": []})
            run.assert_not_called()

    def test_network_retry_but_not_bad_checksums(self):
        with (patch.object(backend.time, "sleep"), patch.object(backend, "out"),
              patch.object(backend, "run", side_effect=[backend.InstallError("curl: (28) timed out"), "ok"]) as run):
            self.assertEqual(backend.aur_download(["git", "fetch"]), "ok")
            self.assertEqual(run.call_count, 2)
        with patch.object(backend, "run", side_effect=backend.InstallError("invalid checksum")) as run:
            with self.assertRaises(backend.InstallError):
                backend.aur_download(["makepkg", "--verifysource"])
            self.assertEqual(run.call_count, 1)

    def test_failed_build_is_cleaned_up_before_next_bundle(self):
        plan = {"apps": self.ids.copy()}
        with (patch.object(backend, "run") as run, patch.object(backend, "out"),
              patch.object(backend, "INTERACTIVE", False),
              patch.object(backend, "aur_build", side_effect=[backend.InstallError("offline"), None]) as build):
            backend.bypass_setup(plan)
        self.assertEqual(plan["apps"], [self.ids[1]])
        self.assertEqual(build.call_count, 2)
        commands = [c.args[0] for c in run.call_args_list]
        self.assertEqual([cmd[0] for cmd in commands], ["useradd", "userdel"] * 2)
        self.assertEqual(commands[0][-1], commands[1][-1])
        self.assertEqual(commands[2][-1], commands[3][-1])

    def test_service_enable_failure_is_reported(self):
        with tempfile.TemporaryDirectory() as root:
            config = Path(root) / "opt/zapret2/config"
            config.parent.mkdir(parents=True)
            config.write_text("# defaults\nNFQWS2_ENABLE=0\n")
            with (patch.object(backend, "MNT", Path(root)), patch.object(backend, "DRY", False),
                  patch.object(backend, "run", side_effect=backend.InstallError("service failed"))):
                with self.assertRaises(backend.InstallError):
                    backend.enable_zapret()
            self.assertEqual(config.read_text(), "# defaults\nNFQWS2_ENABLE=1\n")
