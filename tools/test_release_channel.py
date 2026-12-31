import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/update-center"))
import release_channel as channel


class ReleaseChannelTests(unittest.TestCase):
    def test_repository_path_accepts_release_tags_only(self):
        for base, suffix in (("arch", "x86_64"), ("ubuntu", "apt/amd64")):
            root = "https://furros.ru/repo/"
            self.assertTrue(channel.official(root + "1.0-beta.4.7-rc2/" + suffix, base))
            self.assertFalse(channel.official(root + "./" + suffix, base))
            self.assertFalse(channel.official(root + "../" + suffix, base))

    @unittest.skipUnless(sys.platform == "linux", "Channel activation uses Linux locking")
    def test_failed_apt_source_switch_restores_the_original_mirror_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mirrors, source = root / "mirrors", root / "source"
            mirrors.write_bytes(b"old")
            before = {mirrors: b"old", source: None}
            after = {mirrors: b"new", source: b"deb source"}
            replace = channel.replace

            def failing_replace(path, original, data):
                if path == source:
                    raise OSError("Cannot publish source")
                return replace(path, original, data)

            with patch.object(channel, "CHANNEL_LOCK", root / "lock"), \
                    patch.object(channel, "APT_LIST", source), \
                    patch.object(channel, "managed_ubuntu", return_value=([], before)), \
                    patch.object(channel, "replace", side_effect=failing_replace):
                with self.assertRaisesRegex(OSError, "Cannot publish source"):
                    channel.activate(before, after)
            self.assertEqual(mirrors.read_bytes(), b"old")
            self.assertFalse(source.exists())

    def test_api_includes_prereleases_but_omits_drafts_and_missing_indexes(self):
        complete = [{"name": name, "state": "uploaded"} for name in ("furros.db", "furros.db.sig")]
        rows = [
            {"tag_name": "v1.0-beta.4.7-rc2", "prerelease": True, "assets": complete},
            {"tag_name": "v1.0-beta.4.6", "prerelease": False, "assets": complete},
            {"tag_name": "v1.0-beta.4.8", "draft": True, "assets": complete},
            {"tag_name": "v1.0-beta.4.9", "assets": complete[:1]},
            {"tag_name": "v1.0-beta.5.0", "assets": [*complete[:1], {"name": "furros.db.sig", "state": "new"}]},
        ]
        with patch.object(channel, "fetch", return_value=json.dumps(rows).encode()):
            releases = channel.published_repositories("arch")
        self.assertEqual(list(releases), [channel.GITHUB + row["tag_name"] for row in rows[:2]])

    def test_selection_replaces_a_deleted_release_with_best_usable_signed_source(self):
        deleted = channel.GITHUB + "v1.0-beta.4.8"
        preview = channel.GITHUB + "v1.0-beta.4.7-rc1"
        stable = channel.GITHUB + "v1.0-beta.4.6"
        corrupt = channel.GITHUB + "v1.0-beta.4.9"
        mirror = "https://furros.ru/repo/1.0-beta.4.7/x86_64"
        versions = {stable: ("6", "stable"), preview: ("9", "preview"), mirror: ("9", "preview")}

        def verify(base, url, assets, order, codename):
            self.assertNotEqual(url, deleted)
            if url in versions:
                version, digest = versions[url]
                return channel.Repository(url, version, digest, order)

        with (
            patch.object(channel, "published_repositories", return_value={stable: set(), preview: set(), corrupt: set()}),
            patch.object(channel, "probe", side_effect=verify),
            patch.object(channel, "compare_version", side_effect=lambda base, a, b: int(a) - int(b)),
        ):
            urls, version = channel.newest("arch", [deleted, mirror])
        self.assertEqual(urls, [mirror, preview])
        self.assertEqual(version, "9")

    def test_same_package_version_prefers_newer_release_then_final_release(self):
        rc = channel.GITHUB + "v1.0-beta.4.7-rc2"
        final = channel.GITHUB + "v1.0-beta.4.7"
        older = channel.GITHUB + "v1.0-beta.4.6"
        def verify(base, url, assets, order, codename):
            if url in {rc, final, older}:
                return channel.Repository(url, "9", url, order)

        with (
            patch.object(channel, "published_repositories", return_value={rc: set(), final: set()}),
            patch.object(channel, "probe", side_effect=verify),
        ):
            self.assertEqual(channel.newest("arch", [older]), ([final], "9"))

    def test_open_beta_version_order_and_channel_isolation(self):
        stable = channel.GITHUB + "v1.0-beta.4.7"
        beta = channel.GITHUB + "v1.0-beta5"
        mirror = "https://furros.ru/repo/1.0-beta5/x86_64"
        self.assertEqual(channel.release_order(beta), channel.release_order(mirror))
        self.assertGreater(channel.release_order(beta), channel.release_order(stable))
        self.assertLess(channel.release_order(beta), channel.release_order(channel.GITHUB + "v1.0"))
        for bad in ("v1.0-beta50", "1.0-beta5x", "v1.0-beta5-rc1"):
            self.assertFalse(channel.open_beta(channel.GITHUB + bad))
            self.assertFalse(channel.release_order(channel.GITHUB + bad)[0])

        with (
            patch.object(channel, "published_repositories", return_value={stable: set(), beta: set()}),
            patch.object(channel, "probe", return_value=None) as probe,
        ):
            for configured in [[stable], [mirror], [beta], [stable, mirror]]:
                probe.reset_mock()
                self.assertEqual(channel.newest("arch", configured), ([], None))
                seen = {call.args[1] for call in probe.call_args_list}
                if configured == [stable]:
                    self.assertIn(stable, seen)
                    self.assertNotIn(beta, seen)
                else:
                    self.assertEqual(seen, {beta, mirror} if mirror in configured else {beta})

    def test_offline_registry_retains_verifiable_current_source(self):
        url = channel.GITHUB + "v1.0-beta.4.6-rc2"
        def verify(base, endpoint, assets, order, codename):
            if endpoint == url:
                return channel.Repository(endpoint, "9", "db", order)

        with (
            patch.object(channel, "published_repositories", side_effect=OSError()),
            patch.object(channel, "probe", side_effect=verify),
        ):
            self.assertEqual(channel.newest("arch", [url]), ([url], "9"))
        with patch.object(channel, "published_repositories", return_value={}), patch.object(channel, "probe", return_value=None):
            self.assertEqual(channel.newest("arch", [url]), ([], None))

    def test_ubuntu_candidate_requires_signed_hash_and_matching_base(self):
        filename = "furros-branding_1.0.202612240000_amd64.deb"
        packages = (f"Package: furros-branding\nVersion: 1.0.202612240000\nArchitecture: amd64\n"
                    f"Filename: ./{filename}\n").encode()
        digest = hashlib.sha256(packages).hexdigest()

        def signed_output(base, option, plain, source):
            plain.write_text(f"Origin: FurrOS\nCodename: resolute\nSHA256:\n {digest} {len(packages)} Packages\n")

        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.object(channel, "verify", side_effect=signed_output),
            patch.object(channel, "fetch", side_effect=[b"InRelease", packages] * 2),
        ):
            self.assertEqual(channel.ubuntu_version(Path(tmp), "https://repo", {filename}, "resolute")[0],
                             "1.0.202612240000")
            with self.assertRaisesRegex(ValueError, "different base"):
                channel.ubuntu_version(Path(tmp), "https://repo", {filename}, "noble")
            with patch.object(channel, "fetch", side_effect=[b"InRelease", packages.replace(b"240000", b"250000")]):
                with self.assertRaisesRegex(ValueError, "does not match"):
                    channel.ubuntu_version(Path(tmp), "https://repo", {filename}, "resolute")

    def test_arch_cannot_choose_release_with_missing_branding_or_bad_signature(self):
        version = "1.0.r202612190000-9"
        name = f"furros-branding-{version}-x86_64.pkg.tar.zst"
        desc = (f"%FILENAME%\n{name}\n\n%NAME%\nfurros-branding\n\n%ARCH%\nx86_64\n\n"
                f"%VERSION%\n{version}\n\n%SHA256SUM%\n{'a' * 64}")
        with tempfile.TemporaryDirectory() as tmp, patch.object(channel, "fetch", return_value=b"data"), \
                patch.object(channel, "verify") as verify, patch.object(channel, "command", return_value=desc):
            self.assertEqual(channel.arch_version(Path(tmp), "https://repo", {name, name + ".sig"})[0], version)
            with self.assertRaisesRegex(ValueError, "No compatible"):
                channel.arch_version(Path(tmp), "https://repo", {name})
            verify.side_effect = subprocess.CalledProcessError(1, "gpgv")
            self.assertIsNone(channel.probe("arch", "https://repo", {name, name + ".sig"}, 0, ""))

    def test_arch_preserves_a_custom_mirrorlist(self):
        url = "https://example.net/furros"
        with tempfile.TemporaryDirectory() as tmp, patch.object(channel, "command") as command:
            path = Path(tmp) / "furros-mirrorlist"
            path.write_text(f"Server = {url}\n", encoding="utf-8")
            command.side_effect = ["\n".join(channel.ARCH_POLICY), url]
            with patch.object(channel, "ARCH_LIST", path):
                self.assertEqual(channel.managed_arch(), ([], {}))

    @unittest.skipUnless(sys.platform == "linux", "Channel activation uses Linux locking")
    def test_updater_keeps_the_channel_locked_after_activation(self):
        import fcntl
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lock, path = root / "lock", root / "mirrors"
            path.write_bytes(b"old")
            before, after = {path: b"old"}, {path: b"new"}
            with patch.object(channel, "CHANNEL_LOCK", lock):
                with lock.open("w+") as owner:
                    fcntl.flock(owner, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    with self.assertRaisesRegex(RuntimeError, "in progress"):
                        channel.activate(before, after)
                    self.assertEqual(path.read_bytes(), before[path])
                    worker = (
                        "import sys; sys.path.insert(0,sys.argv[1]); "
                        "import release_channel as c; from pathlib import Path; "
                        "c.CHANNEL_LOCK=Path(sys.argv[2]); p=Path(sys.argv[3]); "
                        "c.activate({p:b'old'}, {p:b'new'})"
                    )
                    subprocess.run([sys.executable, "-IBc", worker, str(Path(channel.__file__).parent),
                                    str(lock), str(path)], stdin=owner, check=True, timeout=10)
                    self.assertEqual(path.read_bytes(), after[path])
                    with self.assertRaisesRegex(RuntimeError, "in progress"):
                        channel.activate(after, before)
                channel.activate(after, before)
                self.assertEqual(path.read_bytes(), before[path])

    @unittest.skipUnless(sys.platform == "linux", "Channel activation uses Linux locking")
    def test_failure_after_either_apt_publication_restores_both_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mirrors, source = root / "mirrors", root / "source"
            before = {mirrors: b"old", source: None}
            after = {mirrors: b"new", source: b"deb source"}
            mirrors.write_bytes(before[mirrors])
            sync = channel.sync_source
            for failed in after:
                def failing_sync(path, value):
                    if path == failed and value == after[path]:
                        raise OSError("directory sync failed")
                    sync(path, value)

                with self.subTest(path=failed), patch.object(channel, "CHANNEL_LOCK", root / "lock"), \
                        patch.object(channel, "APT_LIST", source), \
                        patch.object(channel, "managed_ubuntu", return_value=([], before)), \
                        patch.object(channel, "sync_source", side_effect=failing_sync):
                    with self.assertRaisesRegex(OSError, "directory sync failed"):
                        channel.activate(before, after)
                    self.assertEqual(mirrors.read_bytes(), b"old")
                    self.assertFalse(source.exists())

    @unittest.skipUnless(sys.platform == "linux", "Channel activation uses Linux locking")
    def test_apt_rollback_keeps_mirrors_while_list_is_still_visible(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mirrors, source = root / "mirrors", root / "source"
            before = {mirrors: None, source: None}
            after = {mirrors: b"new", source: b"deb source"}
            replace = channel.replace

            def failing_replace(path, old, value):
                if path == source and value is None:
                    raise OSError("unlink refused")
                replace(path, old, value)

            with patch.object(channel, "CHANNEL_LOCK", root / "lock"), \
                    patch.object(channel, "APT_LIST", source), \
                    patch.object(channel, "managed_ubuntu", return_value=([], before)), \
                    patch.object(channel, "replace", side_effect=failing_replace), \
                    patch.object(channel, "sync_source", side_effect=[None, OSError("sync failed")]):
                with self.assertRaisesRegex(RuntimeError, "Could not restore"):
                    channel.activate(before, after)
                self.assertEqual(mirrors.read_bytes(), b"new")
                self.assertEqual(source.read_bytes(), b"deb source")

    @unittest.skipUnless(sys.platform == "linux", "Channel activation uses Linux locking")
    def test_only_stock_local_apt_packages_are_switched_to_cache(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            local = root / "local.list"
            with patch.object(channel, "APT_LOCAL", local), patch.object(channel, "CHANNEL_LOCK", root / "lock"), \
                    patch.object(channel, "APT_MIRRORS", root / "mirrors"), patch.object(channel, "APT_LIST", root / "source"):
                for entry in (channel.APT_LOCAL_DIRECT, channel.APT_LOCAL_SOURCE):
                    local.write_bytes(entry + b"\n")
                    self.assertTrue(channel.managed_ubuntu()[1])
                    self.assertEqual(local.read_bytes(), entry + b"\n")
                    channel.prepare_local_apt()
                    self.assertEqual(local.read_bytes(), channel.APT_LOCAL_SOURCE + b"\n")
                    self.assertTrue(channel.managed_ubuntu()[1])
                for other in (channel.APT_LOCAL_DIRECT + b" # keep", b"deb file:/elsewhere ./", b""):
                    local.write_bytes(other)
                    self.assertFalse(channel.managed_ubuntu()[1])
                    channel.prepare_local_apt()
                    self.assertEqual(local.read_bytes(), other)
