"""The recovery command targets one archived package set, only from a persistent console."""
import contextlib
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "repair_x11", Path(__file__).resolve().parents[1] / "src/drivers/repair_x11.py")
repair = importlib.util.module_from_spec(spec)
spec.loader.exec_module(repair)


class RecoveryTest(unittest.TestCase):
    def setUp(self):
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.enterContext(patch.object(repair, "system"))
        self.local = self.enterContext(patch.object(repair, "installed", return_value=repair.AFFECTED))
        self.read = self.enterContext(patch.object(repair, "read", return_value="PackageRequired PackageTrustedOnly"))
        self.run = self.enterContext(patch.object(repair.subprocess, "run"))
        self.confirm = self.enterContext(patch("builtins.input", return_value="n"))

    def tty(self):
        self.enterContext(patch.dict(os.environ, {"DISPLAY": "", "WAYLAND_DISPLAY": ""}))
        self.enterContext(patch.object(repair.os, "geteuid", create=True, return_value=1000))
        for stream in (repair.sys.stdout, repair.sys.stdin):
            self.enterContext(patch.object(stream, "isatty", return_value=True))

    def test_temporary_boot_or_read_only_fs(self):
        for fs in ("overlay", "tmpfs", "ramfs", "squashfs", "aufs", "erofs", ""):
            with self.subTest(fs=fs), self.assertRaises(ValueError):
                repair.persistent("rw", fs, "rw,relatime")
        with self.assertRaises(ValueError):
            repair.persistent("quiet systemd.volatile=overlay", "btrfs", "rw")
        with self.assertRaises(ValueError):
            repair.persistent("", "btrfs", "ro,subvol=rw")
        for fs in ("btrfs", "ext4"):
            repair.persistent("quiet other=systemd.volatile=overlay", fs, "rw,relatime")

    def test_readonly_and_idempotent(self):
        self.assertEqual(repair.main(["--check"]), 0)
        self.local.return_value = repair.RESTORED
        self.assertEqual(repair.main([]), 0)
        self.run.assert_not_called()
        self.confirm.assert_not_called()

    def test_only_exact_package_set(self):
        for name in repair.AFFECTED:
            for candidate in (None, "580.196.11-2", "26.1.0-5"):
                versions = dict(repair.AFFECTED)
                if candidate is None:
                    del versions[name]
                else:
                    versions[name] = candidate
                self.local.return_value = versions
                with self.subTest(name=name, candidate=candidate), self.assertRaises(ValueError):
                    repair.main([])
        self.run.assert_not_called()
        self.confirm.assert_not_called()

    def test_untrusted_or_unverifiable_policy(self):
        for mode in ("", "PackageNever PackageTrustedOnly", "PackageRequired PackageTrustAll",
                     "PackageRequired PackageOptional", "PackageRequired PackageTrustedOnly PackageTrustAll"):
            self.read.return_value = mode
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                repair.main(["--check"])
        self.run.assert_not_called()

    def test_rejects_options_and_noninteractive_invocation(self):
        for option in ("--force", "--noconfirm", "--root", "nvidia-utils"):
            with self.assertRaises(ValueError):
                repair.main([option])
        self.tty()
        with patch.object(repair.os, "geteuid", return_value=0), self.assertRaises(ValueError):
            repair.main([])
        for name in ("DISPLAY", "WAYLAND_DISPLAY"):
            with patch.dict(os.environ, {name: "active"}), self.assertRaises(ValueError):
                repair.main([])
        self.run.assert_not_called()
        self.confirm.assert_not_called()

    def test_cancel_before_preparation(self):
        self.tty()
        self.assertEqual(repair.main([]), 0)
        self.run.assert_not_called()

    def test_changed_versions_before_confirmation(self):
        self.tty()
        self.confirm.return_value = "y"
        self.local.side_effect = [repair.AFFECTED, repair.RESTORED]
        with patch.object(repair, "prepare", return_value=[]), \
                patch.object(repair.tempfile, "TemporaryDirectory") as tmp, self.assertRaises(ValueError):
            tmp.return_value.__enter__.return_value = "."
            repair.main([])
        self.run.assert_not_called()

    def test_installs_exactly_the_verified_files_without_restart(self):
        self.tty()
        self.confirm.return_value = "y"
        files = ["/var/tmp/" + p for p in repair.ARCHIVE]
        self.local.side_effect = [repair.AFFECTED, repair.AFFECTED, repair.RESTORED]
        with patch.object(repair, "prepare", return_value=files), \
                patch.object(repair.tempfile, "TemporaryDirectory") as tmp:
            tmp.return_value.__enter__.return_value = "."
            self.assertEqual(repair.main([]), 0)
        self.run.assert_called_once_with(["/usr/bin/sudo", "--", repair.PACMAN, "-U", "--", *files], check=True)
        self.read.assert_called_with(repair.PACMAN, "-Dk")

    def test_bad_cache_or_download(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            cache = folder / "cache"
            cache.mkdir()
            (cache / "package").write_bytes(b"expected")
            digest = hashlib.sha256(b"expected").hexdigest()
            with patch.object(repair, "CACHE", cache):
                path = repair.obtain(folder, "xorg-server", "package", digest)
                self.assertEqual(path.read_bytes(), b"expected")
                self.run.assert_not_called()
                path.write_bytes(b"changed")
                (cache / "package").write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    repair.obtain(folder, "xorg-server", "package", digest)
                self.assertIn("=https", self.run.call_args.args[0])

    def test_only_matching_transaction_after_all_signatures(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            (folder / "archlinux.gpg").write_bytes(b"keyring")
            plan = "\n".join(f"{p} {repair.RESTORED[p]}" for p in repair.ARCHIVE)
            with patch.object(repair, "Path", return_value=folder / "archlinux.gpg"), \
                    patch.object(repair, "obtain", side_effect=lambda d, n, f, h: d / f):
                self.read.return_value = plan
                self.assertEqual(len(repair.prepare(folder)), 3)
                checks = self.run.call_args_list
                self.assertEqual(len(checks), 3)
                for call in checks:
                    args = call.args[0]
                    self.assertEqual(args[0], "/usr/bin/gpgv")
                    self.assertEqual(args[-2], args[-1] + ".sig")
                    self.assertTrue(call.kwargs["check"])
                for changed in ("", plan + "\nextra 1", plan.replace("21.1.26-1", "26.1.0-4")):
                    self.read.return_value = changed
                    with self.assertRaises(ValueError):
                        repair.prepare(folder)


class RepairLanguage(unittest.TestCase):
    def test_all_messages_available_without_translation_files(self):
        for key, texts in repair.MESSAGES.items():
            self.assertEqual(len(texts), len(repair.LANGUAGES), key)
            for lang, value in zip(repair.LANGUAGES, texts):
                with self.subTest(key=key, lang=lang):
                    self.assertTrue(value.strip())
                    with patch.dict(os.environ, {"LANG": lang + "_" + lang.upper() + ".UTF-8"}, clear=True):
                        self.assertEqual(repair.message(key), value)

    def test_message_locale_and_fallback(self):
        with patch.dict(os.environ, {"LANG": "de_DE", "LC_MESSAGES": "ru_RU.UTF-8"}, clear=True):
            self.assertIn("Временная система", repair.message("temporary"))
            for override in ("C", "C.UTF-8", "da_DK.UTF-8", "en_US.UTF-8"):
                os.environ["LC_ALL"] = override
                self.assertIn("Temporary snapshot", repair.message("temporary"))
            os.environ["LC_ALL"] = "pl_PL.UTF-8"
            with self.assertRaisesRegex(ValueError, "Migawka tymczasowa"):
                repair.persistent("", "overlay", "rw")
