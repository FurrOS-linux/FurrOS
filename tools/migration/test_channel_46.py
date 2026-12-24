from contextlib import nullcontext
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
            self.assertEqual(call.call_args.args[0], ["/usr/bin/sudo", "-H", "-u", "#1000", "--",
                                                     "/usr/bin/env", "FURROS_KEEP_UPDATE_CHANNEL=1", ch.UPDATER])
        with patch.dict(ch.os.environ, SUDO_UID="0"), patch.object(ch.Path, "exists", return_value=True), \
                patch.object(ch.subprocess, "run") as call, self.assertRaisesRegex(RuntimeError, "root"):
            ch.native_update(early=True)
        call.assert_not_called()

    def test_repair_is_needed_only_on_affected_arch_46_installations(self):
        fields = {"VERSION_ID": ch.TARGET, "ID_LIKE": "arch"}
        for installed, comparison, automount, result in [
            ("-3", "-1", True, True), ("-3", "-1", False, False), ("-11", "0", True, False),
        ]:
            with patch.object(ch, "lines", side_effect=[["furros-branding 1.0.r202612190000" + installed],
                                                        [comparison]]), \
                    patch.object(ch, "arch_boot_automount", return_value=automount):
                self.assertEqual(ch.needs_arch_boot_update(fields), result)

    def test_arch_migration_uses_signed_channel_updater_for_boot_automount(self):
        def index(desc, url, work):
            (work / "furros-branding-test.pkg.tar.zst").touch()
            return "1.0.r202612190000-11"

        with patch.object(ch, "arch_boot_automount", return_value=True), \
                patch.object(ch, "fetch"), patch.object(ch, "verify") as verify, \
                patch.object(ch, "verify_arch_index", side_effect=index) as archive, \
                patch.object(ch, "lines", return_value=["0"]), \
                patch.object(ch.subprocess, "check_output", side_effect=["index", b"#!/bin/bash\n"]):
            with ch.migration_updater("arch", ch.urls("arch")[0]) as updater:
                path = Path(updater)
                self.assertEqual(path.read_bytes(), b"#!/bin/bash\n")
                self.assertEqual(path.stat().st_mode & 0o777, 0o700)
                verify.assert_called_once()
                archive.assert_called_once()
            self.assertFalse(path.exists())

    def test_native_45_updater_gets_a_locale_without_overriding_the_user(self):
        for value in (None, "", "ru_RU.UTF-8", "pl_PL.UTF-8"):
            env = {"LC_ALL": "C.UTF-8"}
            if value is not None:
                env["LANG"] = value
            with patch.dict(ch.os.environ, env, clear=True), patch.object(ch.subprocess, "run") as call:
                ch.native_update()
                call.assert_called_once_with([ch.UPDATER],
                                             env=dict(env, LANG=value or "C.UTF-8", FURROS_KEEP_UPDATE_CHANNEL="1"),
                                             check=True)
                self.assertEqual(ch.os.environ.get("LANG"), value)

    @unittest.skipUnless(Path("/usr/bin/dpkg").is_file(), "needs Debian version comparison")
    def test_confirmed_apt_repository(self):
        packages = b"Package: furros-branding\nVersion: 1.0.202612190100\nArchitecture: amd64\n"
        metadata = ("Origin: FurrOS\nCodename: resolute\nVersion: " + ch.TARGET + "\nSHA256:\n"
                    f" {hashlib.sha256(packages).hexdigest()} {len(packages)} Packages\nSHA512:\n")
        ch.verify_apt_index(metadata, packages)
        for value in ("1.0.202612190100-1ubuntu1", "2:1.0.20270101~rc2-3", "1.1.0+build1"):
            self.assertTrue(ch.apt_at_least(value, "1.0.202612190000"))
        for value in ("1.0.202612190000~rc1", "1.0.202612161825", "", "--help"):
            self.assertFalse(ch.apt_at_least(value, "1.0.202612190000"))
        for text, data in [(metadata, packages + b"\n"), (metadata.replace("4.6", "4.5"), packages),
                           (metadata.replace("SHA256:", "MD5Sum:"), packages),
                           (metadata.replace("resolute", "noble"), packages)]:
            with self.assertRaises(RuntimeError):
                ch.verify_apt_index(text, data)

    def arch_desc(self, version, digest=ch.INITIAL_BRANDING_SHA256):
        return (f"%FILENAME%\nfurros-branding-{version}-x86_64.pkg.tar.zst\n\n%NAME%\nfurros-branding\n\n"
                f"%VERSION%\n{version}\n\n%ARCH%\nx86_64\n\n%SHA256SUM%\n{digest}\n")

    def test_arch_release_and_key(self):
        version = "1.0.r202612190000-3"
        desc = self.arch_desc(version)
        with patch.object(ch, "fetch") as fetch:
            self.assertEqual(ch.verify_arch_index(desc, "https://furros.xyz", Path(".")), version)
            for value in [desc.replace("x86_64", "any"), desc + "\n" + desc, "",
                          desc.replace("furros-branding-", "../furros-branding-"),
                          desc.replace("190000", "150306", 1), self.arch_desc("1.0-1", "not a digest")]:
                with self.assertRaises(RuntimeError):
                    ch.verify_arch_index(value, "https://furros.xyz", Path("."))
            fetch.assert_not_called()
        status = f"[GNUPG:] VALIDSIG {ch.SIGNER} 2026-12-19 1797638400 0 4 0 22 10 00 {ch.SIGNER}"
        ch.validate_signer(status)
        for text in [status.replace(ch.SIGNER, "0" * 40), status + "\n[GNUPG:] REVKEYSIG 123", "", "VALIDSIG"]:
            with self.assertRaises(RuntimeError):
                ch.validate_signer(text)

    def test_changed_arch_branding_requires_matching_hash_signature_and_build(self):
        data = b"new signed branding package"
        sha = hashlib.sha256(data).hexdigest()
        url = "https://furros.xyz"
        with tempfile.TemporaryDirectory() as tmp, patch.object(ch, "verify") as verify, \
                patch.object(ch, "fetch", side_effect=lambda url, p, **kw: p.write_bytes(data)) as fetch:
            root = Path(tmp)
            for version in ("1.0.r202612190000-4", "1.0.r202612240010-1", "2:1.0.rc2+all-2.1"):
                with self.subTest(version=version), patch.object(ch, "lines", side_effect=[["1"], [ch.TARGET]]):
                    self.assertEqual(ch.verify_arch_index(self.arch_desc(version, sha), url, root), version)
            self.assertEqual(verify.call_count, 3)
            self.assertEqual(fetch.call_count, 6)
            for rank, digest, marker in ((["-1"], sha, ch.TARGET), (["1"], "a" * 64, ch.TARGET),
                                         (["1"], sha, "1.0-beta.4.7"), (["1"], sha, "1.0-beta.4.5")):
                with patch.object(ch, "lines", side_effect=[rank, [marker]]), self.assertRaises(RuntimeError):
                    ch.verify_arch_index(self.arch_desc("1.1-1", digest), url, root)
            verify.side_effect = RuntimeError("signature rejected")
            with patch.object(ch, "lines", return_value=["1"]), self.assertRaisesRegex(RuntimeError, "signature"):
                ch.verify_arch_index(self.arch_desc("1.1-1", sha), url, root)

    def test_older_branding_is_rejected_before_switching_repositories(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(ch, "verify"), patch.object(ch, "fetch"), \
                patch.object(ch.subprocess, "check_output", return_value=self.arch_desc("1.0.r202612190000-3")), \
                patch.object(ch, "lines", side_effect=[["furros-branding 1.0.r202612190000-12"], ["-1"]]):
            with self.assertRaisesRegex(RuntimeError, "новее"):
                ch.verify_repository("arch", "https://furros.xyz", Path(tmp))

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

    def test_old_42_github_source_is_accepted_only_on_its_own(self):
        source = "https://github.com/alexmoondev/FurrOS/releases/download/x86_64-beta.4.2-test"
        servers = [source]
        raw = ch.source_bytes("arch", servers)
        ch.validate_arch(raw, servers, ch.POLICY)
        with self.assertRaises(RuntimeError):
            ch.validate_arch(raw, servers, ch.POLICY - {"DatabaseRequired"})
        for invalid in ([source + "-other"], [source, "https://furros.ru/repo/x86_64"]):
            with self.assertRaises(RuntimeError):
                ch.validate_arch(ch.source_bytes("arch", invalid), invalid, ch.POLICY)
        with patch.object(ch, "verify_repository") as verify, \
                patch.object(ch.tempfile, "TemporaryDirectory", return_value=nullcontext("/var/tmp/test")):
            target = ch.urls("arch")[0]
            self.assertEqual(ch.reachable("arch", servers), target)
            self.assertEqual(verify.call_args.args[:2], ("arch", target))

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

    def test_repair_ubuntu_live_sources_and_preserve_custom(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with patch.multiple(ch, APT_SYSTEM=root/"sources.list", UBUNTU_MIRRORS=root/"main.mirrors",
                                SECURITY_MIRRORS=root/"security.mirrors"):
                raw = "".join(f"deb https://mirror.selectel.ru/ubuntu resolute{suffix} main restricted universe multiverse\n"
                              for suffix in ("", "-updates", "-backports", "-security"))
                ch.APT_SYSTEM.write_text(raw)
                plan = ch.ubuntu_mirror_repair()
                self.assertEqual(len(plan), 3)
                ch.apply_arch_mirror_repair(plan)
                self.assertEqual(ch.ubuntu_mirror_repair(), [])
                self.assertEqual(ch.APT_SYSTEM.read_text().count("mirror+file:"), 4)
                for path in (ch.UBUNTU_MIRRORS, ch.SECURITY_MIRRORS):
                    self.assertGreaterEqual(len(set(path.read_text().splitlines())), 3)
                ch.APT_SYSTEM.write_text(raw.replace("mirror.selectel.ru", "custom.example"))
                self.assertEqual(ch.ubuntu_mirror_repair(), [])

    def test_single_project_mirror_triggers_repair(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(ch, "ARCH_LIST", Path(tmp)/"list"):
            for count, expected in ((1,True),(4,False)):
                ch.ARCH_LIST.write_bytes(ch.source_bytes("arch", ch.urls("arch")[:count]))
                self.assertEqual(ch.incomplete_channel("arch"), expected)

    def test_arch_mirror_repair_only_expands_the_stock_geo_list(self):
        geo = b"Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n"
        fastly = b"Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n"
        edge = b"Server = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n"
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "mirrorlist"
            original = b"# Arch Linux\n#" + geo + geo
            with patch.multiple(ch, ARCH_MIRRORS=path, PACMAN_CONFIG=path.parent / "pacman.conf"):
                for custom in (fastly, geo + fastly, b"Include = /etc/custom\n" + geo):
                    path.write_bytes(custom)
                    self.assertEqual(ch.arch_mirror_repair(), [])
                path.write_bytes(original)
                plan = ch.arch_mirror_repair()
                self.assertEqual(path.read_bytes(), original)
                self.assertFalse(path.with_suffix(".before-46").exists())
                ch.apply_arch_mirror_repair(plan)
                self.assertEqual(path.read_bytes(), b"# Arch Linux\n#" + geo + fastly + geo + edge)
                self.assertEqual(path.with_suffix(".before-46").read_bytes(), original)
                self.assertEqual(ch.arch_mirror_repair(), [])

    def test_inline_arch_fallbacks_preserve_custom_servers_and_furros(self):
        geo = b"Server = " + ch.ARCH_GEO + b"\n"
        fastly = b"Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n"
        edge = b"Server = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n"
        custom = b"Server = https://custom.example/$repo/os/$arch\n"
        original = (b"[options]\nSigLevel = Required DatabaseOptional\n"
                    + b"[core]\n" + geo + b"[extra] # Arch\n" + geo + custom
                    + b"[multilib]\n" + geo + b"[furros]\n" + geo)
        expected = (b"[options]\nSigLevel = Required DatabaseOptional\n"
                    + b"[core]\n" + fastly + geo + edge + b"[extra] # Arch\n" + geo + custom
                    + b"[multilib]\n" + fastly + geo + edge + b"[furros]\n" + geo)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            conf = root / "pacman.conf"
            conf.write_bytes(original)
            with patch.multiple(ch, PACMAN_CONFIG=conf, ARCH_MIRRORS=root / "mirrorlist"):
                plan = ch.arch_mirror_repair()
                self.assertEqual(plan, [(conf, original, expected)])
                self.assertEqual(conf.read_bytes(), original)
                ch.apply_arch_mirror_repair(plan)
                self.assertEqual(conf.read_bytes(), expected)
                self.assertEqual((root / "pacman.conf.before-46").read_bytes(), original)
                self.assertEqual(ch.arch_mirror_repair(), [])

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

    def test_automount_repair_skips_mirror_without_fixed_package(self):
        mirrors = ch.urls("arch")
        with patch.object(ch.tempfile, "TemporaryDirectory", side_effect=lambda **kw: DummyDir()), \
                patch.object(ch, "verify_repository", side_effect=["old", ch.BOOT_BRANDING]), \
                patch.object(ch, "lines", side_effect=[["-1"], ["0"]]):
            self.assertEqual(ch.reachable("arch", mirrors, boot_fix=True), mirrors[1])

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
                    patch.object(ch, "arch_mirror_repair", return_value=(b"geo", b"fallbacks")) as plan, \
                    patch.object(ch, "apply_arch_mirror_repair") as repair, \
                    patch.object(ch, "arch_boot_automount", return_value=False), \
                    patch.object(ch, "native_update", side_effect=lambda **kw: self.assertEqual(
                        repair.call_count, int(base == "arch"))) as updater:
                uname.return_value.machine = "x86_64"
                ch.run(base, False)
                check.assert_called_once_with(base, servers)
                switch.assert_not_called()
                self.assertEqual(plan.call_count, int(base == "arch"))
                updater.assert_called_once_with(early=False, updater=ch.UPDATER)

    def test_no_failed_probe_or_check_mutates_sources(self):
        with patch.object(ch.os, "geteuid", create=True, return_value=0), \
                patch.object(ch.os, "uname", create=True) as uname, \
                patch.object(ch.os, "access", return_value=True), \
                patch.object(ch, "ordinary", return_value=True), \
                patch.object(ch, "installed", return_value="1.0-beta.4.5"), \
                patch.object(ch, "sources", return_value=[]), \
                patch.object(ch, "reachable") as probe, patch.object(ch, "configure") as switch, \
                patch.object(ch, "arch_boot_automount", return_value=False), \
                patch.object(ch, "arch_mirror_repair", return_value=(b"geo", b"fallbacks")), \
                patch.object(ch, "apply_arch_mirror_repair") as repair:
            uname.return_value.machine = "x86_64"
            probe.return_value = ch.urls("arch")[0]
            ch.run("arch", True)
            probe.side_effect = RuntimeError("no mirrors")
            with self.assertRaises(RuntimeError):
                ch.run("arch", False)
            switch.assert_not_called()
            repair.assert_not_called()


class DummyDir:
    def __enter__(self):
        return "temporary"

    def __exit__(self, *exc):
        return False


if __name__ == "__main__":
    unittest.main()
