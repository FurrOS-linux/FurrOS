import hashlib
import json
from unittest import TestCase
from unittest.mock import patch

import publish_preview as pub


class PreviewGate(TestCase):
    def setUp(self):
        self.commit = "d" * 40
        self.draft = dict(id=45, tag_name="v1.0-beta.4.6-rc2", name="Preview",
                          body="Tested release", draft=True, prerelease=True)
        self.assets = []
        for prefix in ("furros", "furros-ubuntu", "furros-offline"):
            name = f"{prefix}-{pub.VERSION}-x86_64.iso"
            parts = (".ubuntu.part1-of-1", ".ubuntu.sha256") if prefix.endswith("ubuntu") else (
                ".preview.part1", ".sha256")
            for ext in (*parts, ".sig"):
                self.assets.append(dict(name=name + ext, digest="sha256:" + "1" * 64,
                                        size=1, state="uploaded", id=len(self.assets) + 1))
        for program in (pub.DOWNLOADER, pub.MIGRATION):
            for ext in ("", ".sig", ".sha256"):
                self.assets.append(dict(name=program + ext, digest="sha256:" + "1" * 64,
                                        size=1, state="uploaded", id=len(self.assets) + 1))
        feeds = {"furros.db": "sha256:" + "2" * 64, "InRelease": "sha256:" + "3" * 64}
        check = patch.object(pub.update_feeds, "expected_assets", return_value=feeds)
        check.start()
        self.addCleanup(check.stop)
        for name, digest in feeds.items():
            self.assets.append(dict(name=name, digest=digest, size=1, state="uploaded", id=len(self.assets) + 1))

    def test_signed_native_updates_are_required_for_both_bases(self):
        for idx in [-1, -2]:
            items = list(self.assets)
            items[idx] = {**items[idx], "digest": "sha256:" + "a" * 64}
            with self.assertRaisesRegex(ValueError, "native update"):
                pub.seal(self.draft, items, self.commit)
            items.pop(idx)
            with self.assertRaisesRegex(ValueError, "native update"):
                pub.seal(self.draft, items, self.commit)

    def test_asset_downloads_do_not_change_identity(self):
        target = {"object": {"type": "commit", "sha": self.commit}}
        def capture():
            with patch.object(pub, "get", side_effect=[self.draft, target]), patch.object(
                    pub, "api", return_value=json.dumps([self.assets])):
                return pub.load(45, self.commit)
        before = capture()
        self.assets[0]["download_count"] = 42
        self.assertEqual(before, capture())
        self.assets[0]["id"] = 99
        self.assertNotEqual(before, capture())

    def test_digest_and_notes_are_bound_to_draft_and_commit(self):
        original = pub.seal(self.draft, self.assets, self.commit)
        self.assertEqual(original, pub.seal(self.draft, self.assets[::-1], self.commit))
        for key, value in (("id", 24), ("body", "other"), ("name", "other")):
            self.assertNotEqual(original, pub.seal({**self.draft, key: value}, self.assets, self.commit))
        self.assertNotEqual(original, pub.seal(self.draft, self.assets, "a" * 40))
        self.assets[0]["digest"] = "sha256:" + "2" * 64
        self.assertNotEqual(original, pub.seal(self.draft, self.assets, self.commit))

    def test_reject_incomplete_or_extra_assets(self):
        pub.seal(self.draft, self.assets, self.commit)
        for program in (pub.DOWNLOADER, pub.MIGRATION):
            with self.assertRaises(ValueError):
                pub.seal(self.draft, [a for a in self.assets if not a["name"].startswith(program)], self.commit)
        for assets in (self.assets[:-1], self.assets[1:], self.assets * 2,
                       self.assets + [{**self.assets[0], "name": "unverified.exe"}]):
            with self.assertRaises(ValueError):
                pub.seal(self.draft, assets, self.commit)
        self.assets[0]["name"] = self.assets[0]["name"].replace("part1", "part2")
        with self.assertRaises(ValueError):
            pub.seal(self.draft, self.assets, self.commit)

    def test_migration_pin_and_signature_are_required(self):
        body = b"#!/usr/bin/env bash\nexit 0\n"
        digest = hashlib.sha256(body).hexdigest()
        command = pub.migration_command(self.draft["tag_name"], digest)
        self.assertIn(f"/{self.draft['tag_name']}/{pub.MIGRATION}", command)
        self.assertIn(digest + "  upgrade.sh", command)
        self.assertIn("sha256sum -c - && sudo bash", command)
        with self.assertRaises(ValueError):
            pub.migration_command(self.draft["tag_name"] + "'", digest)
        with self.assertRaises(ValueError):
            pub.migration_command(self.draft["tag_name"], "00")
        files = {pub.MIGRATION: body, pub.MIGRATION + ".sig": b"signature",
                 pub.MIGRATION + ".sha256": f"{digest}  {pub.MIGRATION}\n".encode()}
        items = {name: dict(id=idx, size=len(data), digest="sha256:" + hashlib.sha256(data).hexdigest())
                 for idx, (name, data) in enumerate(files.items())}
        with patch.object(pub, "api", side_effect=[body, files[pub.MIGRATION + ".sha256"], b"signature"]), \
                patch.object(pub, "verify") as verify:
            pub.verify_program(items, pub.MIGRATION, 1024)
            verify.assert_called_once_with(body, b"signature")
        with patch.object(pub, "api", return_value=body + b"#"), self.assertRaises(ValueError):
            pub.verify_program(items, pub.MIGRATION, 1024)

    def test_stable_and_existing_releases_are_never_modified(self):
        for key, value in (("prerelease", False), ("draft", False), ("tag_name", "v1.0-beta.4.6")):
            with self.assertRaises(ValueError):
                pub.seal({**self.draft, key: value}, self.assets, self.commit)

    def test_release_key_is_pinned(self):
        self.assertEqual(hashlib.sha256(pub.PUBLIC_KEY).hexdigest(),
                         "003067640146417edf3eb3a032904c8fc7c2b333ff47269de1c775d014d979ce")
        with patch.object(pub.subprocess, "check_output", return_value=b"[GNUPG:] VALIDSIG other 0"):
            with self.assertRaises(ValueError):
                pub.verify(b"data", b"sig")

    def test_publication_preserves_exact_rc_tag_and_prerelease(self):
        release_id, tag = self.draft["id"], self.draft["tag_name"]
        draft = {**self.draft, "body": pub.migration_command(tag, "1" * 64)}
        manifest = pub.seal(draft, self.assets, self.commit)
        assets = {item["name"]: item for item in self.assets}
        assets[pub.MANIFEST] = dict(id=202, size=len(manifest))
        assets[pub.MANIFEST + ".sig"] = dict(id=203, size=1)
        result = {**draft, "draft": False, "html_url": "https://example.org/preview"}
        with patch.object(pub, "check_runs", return_value=True), patch.object(pub, "verify"), \
                patch.object(pub, "verify_images"), patch.object(pub, "load", return_value=(manifest, assets)), \
                patch.object(pub, "api") as api:
            api.side_effect = [manifest, b"s", json.dumps(result)]
            pub.publish(release_id, self.commit)
            self.assertIn(f"tag_name={tag}", api.call_args.args)
            self.assertIn("prerelease=true", api.call_args.args)
            self.assertIn("make_latest=false", api.call_args.args)
            for change in ({"tag_name": "untagged-1"}, {"id": 46}, {"prerelease": False}, {"draft": True}):
                with self.subTest(change=change), self.assertRaises(RuntimeError):
                    api.side_effect = [manifest, b"s", json.dumps({**result, **change})]
                    pub.publish(release_id, self.commit)

    def test_unrelated_or_failed_ci_cannot_publish(self):
        for overrides in ({"event": "pull_request"}, {"head_sha": "a" * 40}, {"conclusion": "failure"},
                          {"head_repository": {"full_name": "other/repo"}}):
            run = dict(event="push", status="completed", conclusion="success",
                       head_repository={"full_name": pub.REPO}, head_sha=self.commit)
            run.update(overrides)
            with patch.object(pub, "get", side_effect=[{"sha": self.commit}, {"workflow_runs": [run]}]):
                with self.assertRaises(ValueError):
                    pub.check_runs(self.commit)
