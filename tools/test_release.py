import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import qemu_smoke
import stage_preview
import release_downloads as downloads


class DownloadTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.name = "example.iso"

    def part(self, number):
        path = self.folder / f"{self.name}.part{number}"
        path.write_bytes(bytes([number]))
        return path

    def test_r4_download_links(self):
        version = "1.0-beta.4.3.2.1"
        with patch.object(downloads, "verify", return_value=[self.folder / "test.iso.preview.part1"]) as verify:
            table = downloads.table(self.folder, version, "keyring", preview=True)
            verify.assert_called_once_with(self.folder, f"furros-offline-{version}-x86_64.iso", "keyring", True)
            self.assertIn(f"/download/v{version}-r4/", table)
            self.assertNotIn("Lite", table)

    def test_ubuntu_split_requires_exact_count(self):
        image = "furros-ubuntu-1.0-beta.4.5-x86_64.iso"
        files = [self.folder / f"{image}.ubuntu.part{i}-of-2" for i in (1, 2)]
        files[0].write_bytes(b"a")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, image, True)
        files[1].write_bytes(b"b")
        self.assertEqual(downloads.parts(self.folder, image, True), files)
        files[1].rename(self.folder / f"{image}.ubuntu.part2-of-3")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, image, True)

    def test_preview_split_roundtrip(self):
        for prefix in ("furros", "furros-offline", "furros-ubuntu"):
            name = f"{prefix}-{stage_preview.VERSION}-x86_64.iso"
            image = self.folder / name
            image.write_bytes(b"0123456789")
            digest = hashlib.sha256(image.read_bytes()).hexdigest()
            image.with_suffix(".iso.sha256").write_text(f"{digest}  {name}")
            image.with_suffix(".iso.sig").write_bytes(b"test")
            stage = self.folder / prefix
            stage.mkdir()
            stage_preview.split(image, stage, 4)
            pieces = downloads.parts(stage, name, True)
            self.assertEqual([x.stat().st_size for x in pieces], [4, 4, 2])
            self.assertEqual(b"".join(x.read_bytes() for x in pieces), image.read_bytes())
            self.assertEqual(len(list(stage.glob("*.sha256"))), 1)
            self.assertTrue((stage / (name + ".sig")).exists())

    def test_preview_rejects_bad_hash_without_publishing(self):
        name = f"furros-{stage_preview.VERSION}-x86_64.iso"
        image = self.folder / name
        image.write_bytes(b"changed")
        image.with_suffix(".iso.sha256").write_text("0" * 64 + "  " + name)
        dest = self.folder / "result"
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            stage_preview.prepare(self.folder, dest, "unused")
        self.assertFalse(dest.exists())

    def test_45_all_editions(self):
        with patch.object(downloads, "verify", return_value=[]) as verify:
            table = downloads.table(self.folder, "1.0-beta.4.5", "keyring", preview=True)
            self.assertEqual(verify.call_count, 3)
            for name in ("Ubuntu LTS", "Arch Lite", "Arch Offline"):
                self.assertIn(name, table)

    def test_numeric_order(self):
        files = [self.part(i) for i in range(1, 13)]
        self.assertEqual(downloads.parts(self.folder, self.name), files)

    def test_preview_parts_cannot_mix_with_public_parts(self):
        preview = self.folder / (self.name + ".preview.part1")
        preview.write_bytes(b"preview")
        self.assertEqual(downloads.parts(self.folder, self.name, preview=True), [preview])
        self.part(1)
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name, preview=True)

    def test_missing_and_empty(self):
        self.part(1)
        self.part(3)
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)
        self.part(2).write_bytes(b"")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)

    def test_signature_and_checksum_are_both_required(self):
        self.part(1)
        path = self.folder / (self.name + ".sha256")
        digest = hashlib.sha256(b"\x01").hexdigest()
        path.write_text(f"{digest}  {self.name}")
        with patch.object(downloads.subprocess, "Popen") as process:
            verifier = process.return_value.__enter__.return_value
            verifier.returncode = 1
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")
            verifier.returncode = 0
            self.assertEqual(len(downloads.verify(self.folder, self.name, "keyring")), 3)
            self.part(2)
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")


class GuestPlanTests(unittest.TestCase):
    def plan(self, *args, **kwargs):
        script = qemu_smoke.install(*args, **kwargs)
        subprocess.run(["bash", "-n"], input=script, text=True, check=True)
        return json.loads(script.split("<<'PLAN'\n")[1].split("\nPLAN")[0]), script

    def test_fixed_iso_boot(self):
        stage = qemu_smoke.stage_fixed_iso(4909891584)
        subprocess.run(["bash", "-n"], input=stage, text=True, check=True)
        self.assertLess(stage.index("FURROSQA"), stage.index("sgdisk"))
        self.assertLess(stage.index("wipefs -n"), stage.index("sgdisk"))
        self.assertIn("copytoram=y", stage)
        self.assertIn("count=4909891584", stage)
        plan, script = self.plan(True, alongside="free", fixed_iso=True)
        self.assertNotIn("shrink", plan)
        self.assertNotIn("mkfs.ntfs", script)
        # Only the read-only preflight may name the partitioner, in a plan assertion.
        self.assertEqual([line.strip() for line in script.splitlines() if "sgdisk" in line],
                         ['assert recipe["cmd"][0] == "sgdisk"'])
        self.assertIn("furros_keep_windows=$uuid", stage)
        self.assertLess(script.index("RAM_BOOT_OK"), script.index("NO_USB_PREFLIGHT_OK"))
        self.assertLess(script.index("NO_USB_PREFLIGHT_OK"), script.index("submit_plan"))
        self.assertIn("NTFS_OK", script)
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, alongside="shrink", fixed_iso=True)

    def test_kde_session(self):
        plan, script = self.plan(False, desktop="kde")
        self.assertTrue(plan["autologin"])
        self.assertEqual(plan["desktop"], "kde")
        self.assertNotIn("mkfs.ntfs", script)

    def test_alongside(self):
        for mode in ("free", "shrink"):
            plan, script = self.plan(True, alongside=mode)
            self.assertEqual(plan["mode"], "alongside")
            self.assertEqual(plan["esp"], "/dev/vda1")
            self.assertEqual("shrink" in plan, mode == "shrink")
            self.assertLess(script.index("FURROSQA"), script.index("sgdisk"))
            self.assertLess(script.index("wipefs -n"), script.index("sgdisk"))
            self.assertIn('= vda\ntest -z "$(wipefs -n /dev/vda)"', script)
            self.assertGreater(script.index("NTFS_OK"), script.index("furros-installer-backend --install"))
            self.assertNotIn("RELEASE_BYTES", script)
            self.assertNotIn("NTFS_END", script)
