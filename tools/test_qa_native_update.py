from contextlib import chdir
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import qa_native_update as upgrade
import qa_ubuntu_update as ubuntu
import qemu_smoke as qemu


class UpgradeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_old_formats_only_run_on_guarded_blank_disk(self):
        for release in upgrade.RELEASES:
            install = upgrade.install(release)
            self.assertIn('SERIAL /dev/vda)" = FURROSQA', install)
            self.assertIn('wipefs -n /dev/vda', install)
            self.assertIn('test -z "$(ip route show default)"', install)
            self.assertEqual('installer/backend.py' in install, release in ("4.3", "4.3.2"))
        with self.assertRaises(ValueError):
            upgrade.install("4.1")

    def test_ubuntu_45_uses_original_allocation_without_ignoring_other_disks(self):
        baseline = qemu.install(True, ubuntu=True, alongside="free")
        previous = qemu.install(True, ubuntu=True, alongside="free", casper45=True)
        self.assertIn("ALLOCATION_OK", baseline)
        self.assertNotIn("allocation_bytes", previous)
        for check in ("NTFS_OK", "ESP_MSR_OK", "SERIAL /dev/vda", "wipefs -n /dev/vda"):
            self.assertIn(check, previous)
        with self.assertRaises(ValueError):
            qemu.install(True, alongside="free", casper45=True)
        with self.assertRaises(ValueError):
            qemu.install(False, ubuntu=True, alongside="free", casper45=True)

    def test_ubuntu_uses_scratch_network_and_only_verified_packages(self):
        values = dict(FEED_SHA="a" * 64, LAUNCHER_SHA="b" * 64, DEB_VERSION="1.0.202612200200",
                      VERSION=upgrade.feeds.channel.TARGET, TAG=upgrade.feeds.channel.preview_tag())
        for phase in ("before", "migrate", "verify"):
            script = ubuntu.guest(phase, values)
            self.assertIn('SERIAL /dev/vda)" = FURROSQA', script)
            self.assertIn("unshare --mount --net --propagation private", script)
            self.assertIn("UBUNTU46_SCHOOL_OK", script)
            self.assertIn("UBUNTU46_USER_OK", script)
            self.assertIn('blockdev --getro /dev/vdb', script)
            self.assertIn('test ! -e /dev/vdb', script)
            self.assertIn("Do you want to continue?", script)
            self.assertNotIn("Proceed with installation?", script)
            compile(script.split("<<'DIALOG'\n", 1)[1].split("\nDIALOG\n", 1)[0], "dialog", "exec")
            self.assertNotRegex(script, r"@[A-Z0-9_]+@")
            if os.name == "posix" and shutil.which("bash"):
                subprocess.run(["bash", "-n"], input=script.encode(), check=True)
        with self.assertRaises(ValueError):
            ubuntu.guest("migrate", {})
        with self.assertRaises(ValueError):
            ubuntu.guest("other", values)
        pins = json.loads(upgrade.feeds.MANIFEST.read_bytes())["ubuntu"]
        for name in pins:
            (self.root / name).write_bytes(b"modified")
        out = self.root / "payload.tar"
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            ubuntu.prepare(self.root, self.root, self.root / "launcher", out)
        self.assertFalse(out.exists())

    def test_guest_payload_requires_offline_installed_machine(self):
        args = SimpleNamespace(mode="offline", test_aur=False, accel="kvm", timeout=10,
                               code=self.root / "code.fd")
        repo = self.root / "feed,qa.tar"
        repo.write_bytes(b"fixture")
        with chdir(self.root), patch.object(subprocess, "run") as run:
            with self.assertRaises(ValueError):
                qemu.boot(args, "update", "", iso=self.root / "image.iso", repository=repo)
            args.mode = "lite"
            with self.assertRaises(ValueError):
                qemu.boot(args, "update", "", repository=repo)
            run.assert_not_called()
            args.mode = "offline"
            (self.root / "update.log").write_text("QA_OK\n")
            qemu.boot(args, "update", "", repository=repo)
            cmd = run.call_args.args[0]
            self.assertEqual(cmd[cmd.index("-nic") + 1], "none")
            self.assertIn("serial=FURROSDATA", " ".join(cmd))
            self.assertIn("feed,,qa.tar,readonly=on,format=raw", " ".join(cmd))
            self.assertFalse((self.root / "guest.sh").exists())

    def test_only_reviewed_images(self):
        file = self.root / "image.iso"
        file.write_bytes(b"fixture")
        upgrade.require_sha(file, hashlib.sha256(b"fixture").hexdigest())
        with self.assertRaises(ValueError):
            upgrade.require_sha(file, upgrade.RELEASES["4.3"])

    def test_native_script_does_not_inject_a_migrator(self):
        for version in upgrade.RELEASES:
            script = upgrade.update_script(version, "a" * 64, "v1.0-beta.4.6-rc1")
            self.assertIn("PURE_FURROS_UPDATE_OK", script)
            self.assertIn("ARCH_FIRST_SYNC", script)
            self.assertEqual(script.count('cmp "$repo/furros.db" "$local_db"'), 2)
            self.assertIn("unshare --mount --net", script)
            self.assertNotIn("upgrade.sh", script)
            self.assertEqual(script.count("| furros-update"), 2)
            self.assertNotRegex(script, r"@[A-Z0-9_]+@")
        with self.assertRaises(ValueError):
            upgrade.update_script("4.3", "a" * 64, "tag", self.root)
        with self.assertRaises(ValueError):
            upgrade.update_script("4.5", "a" * 64, "tag", self.root, self.root)

    def test_pinned_primary_verifies_database_and_launcher(self):
        launcher = self.root / "switch.sh"
        launcher.write_bytes(b"demo")
        (self.root / "switch.sh.sig").write_bytes(b"demo")
        for file in upgrade.INDEX42:
            (self.root / file).write_bytes(b"demo")
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            upgrade.pinned_source(self.root, launcher)
        hashes = dict.fromkeys(upgrade.INDEX42, hashlib.sha256(b"demo").hexdigest())
        with patch.object(upgrade, "INDEX42", hashes), patch.object(upgrade.publish_preview, "verify") as verify:
            verify.side_effect = ValueError("Invalid launcher")
            with self.assertRaisesRegex(ValueError, "Invalid launcher"):
                upgrade.update_script("4.3", "a" * 64, "tag", self.root, launcher)
            verify.side_effect = None
            script = upgrade.update_script("4.3", "a" * 64, "tag", self.root, launcher)
            self.assertIn("OLD_PRIMARY_STILL_PINNED", script)
            self.assertIn("CHANNEL_SWITCH_OK", script)
            self.assertIn("pty.fork()", script)
            self.assertIn("Proceed with installation?", script)
            compile(script.split("<<\x27DIALOG\x27\n", 1)[1].split("\nDIALOG\n", 1)[0], "dialog", "exec")
            self.assertNotIn("PURE_FURROS_UPDATE_OK", script)
            if os.name == "posix" and shutil.which("bash"):
                subprocess.run(["bash", "-n"], input=script.encode(), check=True)


if __name__ == "__main__":
    unittest.main()
