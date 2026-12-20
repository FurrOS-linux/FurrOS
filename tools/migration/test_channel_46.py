import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import channel_46 as ch


class ReleaseChannel(unittest.TestCase):
    def test_direct_update_requires_managed_files_packages_and_trust(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("ARCH_TRUST", "ARCH_KEY", "BRAND"):
                self.enterContext(patch.object(ch, name, root / name))
            self.enterContext(patch.object(ch, "UPDATER", str(root / "update")))
            self.enterContext(patch.object(ch.os, "access", return_value=True))
            (root / "update").touch()
            ch.ARCH_KEY.touch()
            ch.ARCH_TRUST.write_text(ch.SIGNER + ":4:\n")
            for version in ch.EARLY_ARCH:
                ch.BRAND.write_text(version)
                fields = dict(ID="furros", VERSION_ID=version, ID_LIKE="arch")
                with patch.object(ch, "lines", side_effect=[sorted(ch.BASE_PACKAGES), ["furros-branding"]]):
                    self.assertTrue(ch.early_native(fields))
                with patch.object(ch, "lines", return_value=["furros-branding"]):
                    self.assertFalse(ch.early_native(fields))
                with patch.object(ch, "lines", side_effect=[sorted(ch.BASE_PACKAGES), ["foreign"]]):
                    self.assertFalse(ch.early_native(fields))
                self.assertFalse(ch.early_native({**fields, "ID": "arch"}))
            ch.ARCH_TRUST.write_text("0" * 40 + ":4:\n")
            self.assertFalse(ch.early_native(fields))
            for servers in ch.stock_early_lists():
                raw = ch.source_bytes("arch", servers)
                ch.validate_arch(raw, servers, ch.POLICY)
                with self.assertRaises(RuntimeError):
                    ch.validate_arch(raw + b"# custom", servers, ch.POLICY)

    def test_legacy_update_can_run_yay_only_as_the_invoking_user(self):
        with patch.dict(ch.os.environ, SUDO_UID="1000"), patch.object(ch.subprocess, "run") as call:
            ch.native_update(early=True)
            self.assertEqual(call.call_args.args[0], ["/usr/bin/sudo", "-H", "-u", "#1000", "--", ch.UPDATER])
        with patch.dict(ch.os.environ, SUDO_UID="0"), patch.object(ch.Path, "exists", return_value=True), \
                patch.object(ch.subprocess, "run") as call, self.assertRaisesRegex(RuntimeError, "root"):
            ch.native_update(early=True)
        call.assert_not_called()

    def test_native_45_updater_gets_a_locale_without_overriding_the_user(self):
        for value in (None, "", "ru_RU.UTF-8", "pl_PL.UTF-8"):
            env = {"LC_ALL": "C.UTF-8"}
            if value is not None:
                env["LANG"] = value
            with patch.dict(ch.os.environ, env, clear=True), patch.object(ch.subprocess, "run") as call:
                ch.native_update()
                call.assert_called_once_with([ch.UPDATER], env=dict(env, LANG=value or "C.UTF-8"), check=True)
                self.assertEqual(ch.os.environ.get("LANG"), value)

    def test_confirmed_apt_repository(self):
        packages = b"Package: furros-branding\nVersion: 1.0.202612190100\nArchitecture: amd64\n"
        metadata = ("Origin: FurrOS\nCodename: resolute\nVersion: " + ch.TARGET + "\nSHA256:\n"
                    f" {hashlib.sha256(packages).hexdigest()} {len(packages)} Packages\nSHA512:\n")
        ch.verify_apt_index(metadata, packages)
        for text, data in [(metadata, packages + b"\n"), (metadata.replace("4.6", "4.5"), packages),
                           (metadata.replace("SHA256:", "MD5Sum:"), packages),
                           (metadata.replace("resolute", "noble"), packages)]:
            with self.assertRaises(RuntimeError):
                ch.verify_apt_index(text, data)

    def test_arch_release_and_key(self):
        desc = "%FILENAME%\nfile\n\n%NAME%\nfurros-branding\n\n%VERSION%\n1.0.r202612190000-1\n\n%ARCH%\nx86_64\n"
        ch.verify_arch_index(desc)
        for value in [desc.replace("190000", "150306"), desc.replace("x86_64", "any"), ""]:
            with self.assertRaises(RuntimeError):
                ch.verify_arch_index(value)
        status = f"[GNUPG:] VALIDSIG {ch.SIGNER} 2026-12-19 1797638400 0 4 0 22 10 00 {ch.SIGNER}"
        ch.validate_signer(status)
        for text in [status.replace(ch.SIGNER, "0" * 40), status + "\n[GNUPG:] REVKEYSIG 123", "", "VALIDSIG"]:
            with self.assertRaises(RuntimeError):
                ch.validate_signer(text)

    def test_arch_official_mirrors_only(self):
        import migrate_r4
        for raw in migrate_r4.PINNED_LISTS:
            servers = ch.configured_servers("arch", [(ch.ARCH_LIST, raw)])
            ch.validate_arch(raw, servers, ch.POLICY)
            for other in (raw + b"# custom", raw.replace(b"furros.ru", b"example.org")):
                with self.assertRaises(RuntimeError):
                    ch.validate_arch(other, servers, ch.POLICY)
            with self.assertRaises(RuntimeError):
                ch.validate_arch(raw, servers[::-1], ch.POLICY)
            with self.assertRaises(RuntimeError):
                ch.validate_arch(raw, servers, ch.POLICY - {"PackageRequired"})
        for version in ch.ARCH_SOURCES:
            servers = ch.urls("arch", version)
            raw = ch.source_bytes("arch", servers)
            ch.validate_arch(raw, servers, ch.POLICY)
            with self.assertRaises(RuntimeError):
                ch.validate_arch(raw, servers, ch.POLICY - {"DatabaseRequired"})
            with self.assertRaises(RuntimeError):
                ch.validate_arch(raw, servers[:-1], ch.POLICY)
        for servers in ([], ["https://example.net/repo"],
                        ["https://furros.ru/repo/x86_64", ch.urls("arch")[0]]):
            with self.assertRaises(RuntimeError):
                ch.validate_arch(ch.source_bytes("arch", servers), servers, ch.POLICY)

    def test_pin_switch_backup_restore_and_concurrent_edit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "furros-mirrorlist"
            raw = b"Server = https://furros.ru/repo/x86_64\n"
            path.write_bytes(raw)
            urls = ch.urls("arch")
            with patch.object(ch, "SYNC", root), patch.object(ch, "lines", return_value=urls):
                changes = ch.configure("arch", [(path, raw)], urls[0])
                self.assertEqual(path.read_bytes(), ch.source_bytes("arch", urls))
                self.assertEqual((root / "furros-mirrorlist.before-46").read_bytes(), raw)
                ch.restore(changes, "arch")
                self.assertEqual(path.read_bytes(), raw)
                path.write_bytes(b"edited")
                with self.assertRaises(RuntimeError):
                    ch.configure("arch", [(path, raw)], urls[0])
                self.assertEqual(path.read_bytes(), b"edited")

    def test_retry_expires_only_project_indexes_and_preserves_backup(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "furros-mirrorlist"
            backup = root / "furros-mirrorlist.before-46"
            raw = b"Server = https://furros.ru/repo/x86_64\n"
            path.write_bytes(raw)
            urls = ch.urls("arch")
            indexes = [root / name for name in ("furros.db", "furros.db.sig", "furros.files", "furros.files.sig")]
            other = root / "core.db"
            for index in [*indexes, other]:
                index.write_bytes(b"old")
            mtime = other.stat().st_mtime_ns
            with patch.object(ch, "SYNC", root), patch.object(ch, "lines", return_value=urls):
                ch.configure("arch", [(path, raw)], urls[0])
                for index in indexes:
                    index.touch()
                self.assertEqual(ch.configure("arch", [(path, path.read_bytes())], urls[0]), [])
            self.assertTrue(all(index.stat().st_mtime == 1 for index in indexes))
            self.assertEqual(other.stat().st_mtime_ns, mtime)
            self.assertEqual(backup.read_bytes(), raw)
            self.assertEqual(path.read_bytes(), ch.source_bytes("arch", urls))

    def test_conflicting_backup_stops_before_changing_sources(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "furros-mirrorlist"
            backup = root / "furros-mirrorlist.before-46"
            raw = b"Server = https://furros.ru/repo/x86_64\n"
            path.write_bytes(raw)
            backup.write_bytes(b"other")
            with patch.object(ch, "SYNC", root), self.assertRaises(RuntimeError):
                ch.configure("arch", [(path, raw)], ch.urls("arch")[0])
            self.assertEqual(backup.read_bytes(), b"other")
            self.assertEqual(path.read_bytes(), raw)

    def test_ubuntu_source_install_failure_restores_first_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src, mirrors = root / "list", root / "mirrors"
            with patch.multiple(ch, APT_LIST=src, APT_MIRRORS=mirrors):
                settings = [(mirrors, None), (src, None)]
                src.write_bytes(b"changed")
                with self.assertRaises(RuntimeError):
                    ch.configure("ubuntu", settings, ch.urls("ubuntu")[0])
                self.assertEqual(src.read_bytes(), b"changed")
                self.assertFalse(mirrors.exists())
                src.unlink()
                ch.configure("ubuntu", settings, ch.urls("ubuntu")[0])
                self.assertEqual(src.read_bytes(), ch.APT_SOURCE)
                self.assertIn(b"mirror+file:", ch.APT_SOURCE)
                self.assertEqual(mirrors.read_bytes(), ch.source_bytes("ubuntu", ch.urls("ubuntu")))

    def test_old_ubuntu_lacks_version_file_and_must_be_identifiable(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = 'ID=furros\nID_LIKE="ubuntu debian"\nVERSION="Ubuntu"\nVERSION_ID="26.04"\nVERSION_CODENAME=resolute\n'
            with patch.multiple(ch, OS_RELEASE=root / "release", BRAND=root / "version"):
                ch.OS_RELEASE.write_text(base)
                with patch.object(ch, "lines", return_value=["installed 1.0.202612161825"]):
                    self.assertEqual(ch.installed("ubuntu"), "1.0-beta.4.5")
                with patch.object(ch, "lines", return_value=["installed 1.0.202612200000"]):
                    with self.assertRaises(RuntimeError):
                        ch.installed("ubuntu")
                ch.BRAND.write_text(ch.TARGET)
                self.assertEqual(ch.installed("ubuntu"), ch.TARGET)
                with self.assertRaises(RuntimeError):
                    ch.installed("arch")

    def test_mirror_failure_falls_back_and_never_uses_an_unchecked_response(self):
        with patch.object(ch.tempfile, "TemporaryDirectory", side_effect=lambda **kw: DummyDir()), \
                patch.object(ch, "verify_repository", side_effect=[RuntimeError("signature"), OSError("down"), None]):
            self.assertEqual(ch.reachable("ubuntu"), ch.urls("ubuntu")[2])

    def test_existing_stock_channel_precedes_switch_only_if_signed_for_46(self):
        servers = ["https://furros.ru/repo/x86_64", "https://furros.xyz/repo/x86_64"]
        raw = b"# FurrOS\n\n" + ch.source_bytes("arch", servers)
        self.assertEqual(ch.configured_servers("arch", [(ch.ARCH_LIST, raw)]), servers)
        with patch.object(ch.tempfile, "TemporaryDirectory", side_effect=lambda **kw: DummyDir()), \
                patch.object(ch, "verify_repository") as verify:
            self.assertEqual(ch.reachable("arch", servers), servers[0])
            verify.side_effect = [RuntimeError("old"), None]
            self.assertEqual(ch.reachable("arch", servers), ch.urls("arch")[0])
            verify.side_effect = None
            self.assertEqual(ch.reachable("arch", ["https://unexpected.invalid"]), ch.urls("arch")[0])

    def test_pinned_rollout_preserves_working_native_channel(self):
        arch = ch.urls("arch", "1.0-beta.4.5")
        self.assertTrue(arch[-1].endswith("/v1.0-beta.4.5"))
        for base in ["arch", "ubuntu"]:
            self.assertTrue(ch.urls(base)[-1].endswith("/" + ch.preview_tag()))
        with patch.object(ch.tempfile, "TemporaryDirectory", side_effect=lambda **kw: DummyDir()), \
                patch.object(ch, "verify_repository") as verify:
            self.assertEqual(ch.reachable("arch", arch), arch[0])
            verify.side_effect = [RuntimeError("Still 4.5"), None]
            self.assertEqual(ch.reachable("arch", arch), ch.urls("arch")[0])

    def test_connected_channel_runs_native_update_and_keeps_mirror_config(self):
        for base in ("ubuntu", "arch"):
            servers = ch.urls(base)
            source = ch.source_bytes(base, servers)
            original = ([(ch.ARCH_LIST, source)] if base == "arch"
                        else [(ch.APT_MIRRORS, source), (ch.APT_LIST, ch.APT_SOURCE)])
            with self.subTest(base=base), patch.object(ch.os, "geteuid", create=True, return_value=0), \
                    patch.object(ch.os, "uname", create=True) as uname, \
                    patch.object(ch.os, "access", return_value=True), patch.object(ch, "ordinary", return_value=True), \
                    patch.object(ch, "installed", side_effect=["1.0-beta.4.5", "1.0-beta.4.5", ch.TARGET]), \
                    patch.object(ch, "sources", return_value=original), \
                    patch.object(ch, "reachable", return_value=servers[0]) as check, \
                    patch.object(ch, "package_state", return_value=["furros-branding"]), \
                    patch("builtins.input", return_value="4.6"), patch.object(ch, "configure") as switch, \
                    patch.object(ch, "native_update") as updater:
                uname.return_value.machine = "x86_64"
                ch.run(base, False)
                check.assert_called_once_with(base, servers)
                switch.assert_not_called()
                updater.assert_called_once_with()

    def test_no_failed_probe_or_check_mutates_sources(self):
        with patch.object(ch.os, "geteuid", create=True, return_value=0), \
                patch.object(ch.os, "uname", create=True) as uname, \
                patch.object(ch.os, "access", return_value=True), \
                patch.object(ch, "ordinary", return_value=True), \
                patch.object(ch, "installed", return_value="1.0-beta.4.5"), \
                patch.object(ch, "sources", return_value=[]), \
                patch.object(ch, "reachable") as probe, patch.object(ch, "configure") as switch:
            uname.return_value.machine = "x86_64"
            probe.return_value = ch.urls("arch")[0]
            ch.run("arch", True)
            probe.side_effect = RuntimeError("no mirrors")
            with self.assertRaises(RuntimeError):
                ch.run("arch", False)
            switch.assert_not_called()


class DummyDir:
    def __enter__(self):
        return "temporary"

    def __exit__(self, *exc):
        return False


if __name__ == "__main__":
    unittest.main()
