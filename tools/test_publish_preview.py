import hashlib
import json
from unittest import TestCase
from unittest.mock import patch

import publish_preview as pub


class PreviewGate(TestCase):
    def setUp(self):
        self.commit = "d" * 40
        self.draft = dict(id=45, tag_name="v1.0-beta.4.5-rc2", name="Preview",
                          body="Tested release", draft=True, prerelease=True)
        self.assets = []
        for prefix in ("furros", "furros-ubuntu", "furros-offline"):
            name = f"{prefix}-{pub.VERSION}-x86_64.iso"
            parts = (".ubuntu.part1-of-1", ".ubuntu.sha256") if prefix.endswith("ubuntu") else (
                ".preview.part1", ".sha256")
            for ext in (*parts, ".sig"):
                self.assets.append(dict(name=name + ext, digest="sha256:" + "1" * 64,
                                        size=1, state="uploaded", id=len(self.assets) + 1))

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
        extra = [{**self.assets[0], "name": pub.DOWNLOADER + ext}
                 for ext in ("", ".sig", ".sha256")]
        pub.seal(self.draft, self.assets + extra, self.commit)
        with self.assertRaises(ValueError):
            pub.seal(self.draft, self.assets + extra[:1], self.commit)
        for assets in (self.assets[:-1], self.assets[1:], self.assets * 2,
                       self.assets + [{**self.assets[0], "name": "unverified.exe"}]):
            with self.assertRaises(ValueError):
                pub.seal(self.draft, assets, self.commit)
        self.assets[0]["name"] = self.assets[0]["name"].replace("part1", "part2")
        with self.assertRaises(ValueError):
            pub.seal(self.draft, self.assets, self.commit)

    def test_stable_and_existing_releases_are_never_modified(self):
        for key, value in (("prerelease", False), ("draft", False), ("tag_name", "v1.0-beta.4.5")):
            with self.assertRaises(ValueError):
                pub.seal({**self.draft, key: value}, self.assets, self.commit)

    def test_release_key_is_pinned(self):
        self.assertEqual(hashlib.sha256(pub.PUBLIC_KEY).hexdigest(),
                         "003067640146417edf3eb3a032904c8fc7c2b333ff47269de1c775d014d979ce")
        with patch.object(pub.subprocess, "check_output", return_value=b"[GNUPG:] VALIDSIG other 0"):
            with self.assertRaises(ValueError):
                pub.verify(b"data", b"sig")

    def test_unrelated_or_failed_ci_cannot_publish(self):
        for overrides in ({"event": "pull_request"}, {"head_sha": "a" * 40}, {"conclusion": "failure"},
                          {"head_repository": {"full_name": "other/repo"}}):
            run = dict(event="push", status="completed", conclusion="success",
                       head_repository={"full_name": pub.REPO}, head_sha=self.commit)
            run.update(overrides)
            with patch.object(pub, "get", side_effect=[{"sha": self.commit}, {"workflow_runs": [run]}]):
                with self.assertRaises(ValueError):
                    pub.check_runs(self.commit)
