from pathlib import Path
import copy
import hashlib
import io
import json
import tarfile
import sys
import tempfile
import unittest
from unittest.mock import patch

from test_arch_release import listing
import verify_arch_draft as draft

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/update-center"))
import release_channel as channel


def digest(data):
    return hashlib.sha256(data).hexdigest()


class ArchDraftTest(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.assets = self.home / "assets"
        self.assets.mkdir()
        self.inputs = self.home / "arch.json"
        self.meta = {"tag": draft.arch.TAG}
        for edition in draft.arch.EDITIONS:
            files = {}
            path = self.assets / draft.arch.archive_name(edition)
            with tarfile.open(path, "w") as archive:
                for name in listing(edition)["files"]:
                    data = (name + (edition if name in draft.arch.INDEXES else "")).encode()
                    files[name] = digest(data)
                    item = tarfile.TarInfo(name)
                    item.size = len(data)
                    archive.addfile(item, io.BytesIO(data))
                    if edition == "offline":
                        (self.assets / name).write_bytes(data)
            self.meta[edition] = dict(files=files, size=path.stat().st_size, sha256=digest(path.read_bytes()))
        self.inputs.write_text(json.dumps(self.meta), encoding="utf-8")
        self.enterContext(patch.object(draft.bundle, "MIN_LENGTH", 65536))
        self.images = {"tag": draft.arch.TAG}
        for i, name in enumerate(draft.candidate.IMAGES):
            data = hashlib.shake_256(name.encode()).digest(196608 + i * 8192)
            part = self.assets / (name + ".part1")
            part.write_bytes(data)
            (self.assets / (name + ".sha256")).write_text(f"{digest(data)}  {name}\n", encoding="ascii")
            (self.assets / (name + ".sig")).write_bytes(b"test")
            self.images[name] = dict(length=len(data), sha256=digest(data), parts=[digest(data)],
                                     samples=draft.stage_preview.range_samples([part], len(data)))
        self.enterContext(patch.object(draft.bundle, "manifest", return_value=self.images))
        self.feed = self.enterContext(patch.object(draft.arch.feeds, "verify_arch"))
        self.keys = self.enterContext(patch.object(draft.candidate, "check_keys", return_value={"iso": b"test"}))
        self.pgp = self.enterContext(patch.object(draft.preview, "verify"))
        self.media = self.enterContext(patch.object(draft.downloads, "verify"))
        plan = draft.candidate.plan()
        self.exe = plan["downloader_name"]
        self.migrator = plan["migration"]
        self.assertEqual(self.migrator, "FurrOS-Migrate-to-beta5.sh")
        for name in (self.exe, self.migrator):
            (self.assets / name).write_bytes(name.encode())
            (self.assets / (name + ".sha256")).write_text(f"{digest(name.encode())}  {name}\n", encoding="ascii")
            (self.assets / (name + ".sig")).write_bytes(b"test")
        self.commit = "d" * 40

    def check(self, sealed=False):
        return draft.verify(self.assets, self.inputs, digest(self.exe.encode()), sealed=sealed)

    def exported(self):
        return dict(id=765, url="https://api.github.com/repos/FurrOS-linux/FurrOS/releases/765",
                    target_commitish=self.commit, name=draft.candidate.plan()["title"], body="Проверка двух образов",
                    draft=True, prerelease=True, tag_name=draft.arch.TAG,
                    assets=[dict(name=p.name, state="uploaded", size=p.stat().st_size,
                                 digest="sha256:" + digest(p.read_bytes())) for p in self.assets.iterdir()])

    def test_rc_must_not_include_a_stable_migrator(self):
        (self.assets / "FurrOS-Migrate-to-4.7.sh").write_bytes(b"other channel")
        with self.assertRaisesRegex(ValueError, "unexpected"):
            self.check()

    def test_asset_set_and_signed_seal(self):
        files, initial = self.check()
        self.assertEqual(self.pgp.call_count, 2)
        for tool in (self.exe, self.migrator):
            self.pgp.assert_any_call(tool.encode(), b"test")
        self.assertEqual(self.feed.call_count, 2)
        self.assertEqual(self.media.call_count, 2)
        data = self.exported()
        content = draft.seal(self.assets, data, self.commit, files, initial)
        self.assertEqual(json.loads(content), dict(repository="FurrOS-linux/FurrOS", commit=self.commit,
                                                   tag=draft.arch.TAG, release_id=765, title=data["name"],
                                                   notes=data["body"], files=files))
        data["assets"].reverse()
        self.assertEqual(content, draft.seal(self.assets, data, self.commit, files, initial))
        (self.assets / draft.MANIFEST).write_bytes(content)
        (self.assets / (draft.MANIFEST + ".sig")).write_bytes(b"signed")
        with self.assertRaisesRegex(ValueError, "stale seals"):
            self.check()
        files2, stamp = self.check(sealed=True)
        self.assertEqual(files, files2)
        result = draft.seal(self.assets, self.exported(), self.commit, files2, stamp, sealed=True)
        self.assertEqual(result, content)
        self.pgp.assert_called_with(content, b"signed")
        changed = dict(self.exported(), body="Changed")
        with self.assertRaisesRegex(ValueError, "signed manifest"):
            draft.seal(self.assets, changed, self.commit, files2, stamp, sealed=True)
        self.pgp.side_effect = ValueError("Bad detached signature")
        with self.assertRaisesRegex(ValueError, "Bad detached signature"):
            draft.seal(self.assets, self.exported(), self.commit, files2, stamp, sealed=True)

    def test_reject_wrong_repository_commit_or_state(self):
        files, initial = self.check()
        for key, value in (("id", True), ("url", "https://example.org/765"), ("draft", False),
                           ("prerelease", False), ("name", ""), ("body", " "), ("tag_name", "v4.6"),
                           ("target_commitish", "main"), ("target_commitish", "b" * 40)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                data = self.exported()
                data[key] = value
                draft.seal(self.assets, data, self.commit, files, initial)

    def test_reject_incomplete_or_mutated_asset_metadata(self):
        files, initial = self.check()
        data = self.exported()
        first, rest = data["assets"][0], data["assets"][1:]
        for items in (rest, [], [first] + data["assets"], [None] + rest,
                      [dict(first, name="extra")] + rest, [dict(first, size=True)] + rest,
                      [dict(first, state="new")] + rest, [dict(first, digest="sha256:" + "1" * 64)] + rest):
            with self.assertRaises(ValueError):
                draft.seal(self.assets, dict(data, assets=items), self.commit, files, initial)

    def test_approved_exe_and_program_sidecars(self):
        with self.assertRaisesRegex(ValueError, "checksum differs"):
            draft.verify(self.assets, self.inputs, "e" * 64)
        (self.assets / (self.exe + ".sha256")).write_text(self.exe, encoding="ascii")
        with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
            self.check()

    def test_reject_stale_pins(self):
        name = draft.candidate.IMAGES[0]
        self.images[name]["samples"][1][1] = "f" * 64
        with self.assertRaisesRegex(ValueError, "disagree"):
            self.check()

    def test_reject_unlisted_backup_database(self):
        (self.assets / "furros.db.old").write_bytes(b"other")
        with self.assertRaisesRegex(ValueError, "unexpected"):
            self.check()

    def test_pre_channel_clients_discover_the_complete_verified_repository(self):
        files, _ = self.check()
        archives = {draft.arch.archive_name(e) for e in draft.arch.EDITIONS}
        self.assertEqual(set(draft.candidate.plan()["repository"]),
                         archives | {"*.pkg.tar.zst", "furros.db", "furros.files"})
        self.assertTrue(archives <= files.keys())
        for name, digest in self.meta["offline"]["files"].items():
            self.assertEqual(files[name], "sha256:" + digest)
        exported = dict(self.exported(), draft=False)
        with patch.object(channel, "fetch", return_value=json.dumps([exported])):
            self.assertIn(channel.GITHUB + draft.arch.TAG, channel.published_repositories("arch"))

    def test_pending_flat_repository_cannot_be_substituted(self):
        index = self.assets / "furros.db"
        index.write_bytes(b"other repository")
        with self.assertRaisesRegex(ValueError, "checksum differs"):
            self.check()
        index.unlink()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.check()

    def test_migration_signature_is_mandatory(self):
        (self.assets / (self.migrator + ".sig")).unlink()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.check()

    def test_stable_still_offers_loose_indexes(self):
        with patch.object(draft.candidate, "PRERELEASE", False):
            names = draft.assets_expected(self.meta, self.images, [self.exe])
            self.assertTrue(set(self.meta["offline"]["files"]) <= names.keys())

    def test_both_repository_and_image_verification_errors_propagate(self):
        for api in (self.feed, self.pgp, self.media):
            with self.assertRaisesRegex(ValueError, "signature"):
                api.side_effect = ValueError("signature rejected")
                self.check()
            api.side_effect = None

    def test_archive_contents_and_flat_members(self):
        path = self.assets / draft.arch.archive_name("lite")
        row = copy.deepcopy(self.meta["lite"])
        row["files"]["furros.db"] = "2" * 64
        with self.assertRaisesRegex(ValueError, "Unexpected digest"):
            draft.verify_archive(path, row)
        with tarfile.open(path, "w") as archive:
            for _ in range(2):
                info = tarfile.TarInfo("furros.db")
                info.size = 3
                archive.addfile(info, io.BytesIO(b"abc"))
        row.update(size=path.stat().st_size, files={"furros.db": digest(b"abc")})
        with self.assertRaisesRegex(ValueError, "Unexpected Arch snapshot member"):
            draft.verify_archive(path, row)
        with tarfile.open(path, "w") as archive:
            info = tarfile.TarInfo("furros.db")
            info.type = tarfile.SYMTYPE
            info.linkname = "furros.files"
            archive.addfile(info)
        with self.assertRaisesRegex(ValueError, "Unexpected Arch snapshot member"):
            draft.verify_archive(path, row)

    def test_incomplete_or_extra_files(self):
        (self.assets / "old.iso").write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "unexpected"):
            self.check()
        (self.assets / "old.iso").unlink()
        (self.assets / (self.exe + ".sig")).unlink()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.check()

    def test_reject_duplicate_input_fields_and_mid_run_changes(self):
        original = self.inputs.read_bytes()
        self.inputs.write_bytes(b'{"tag":"other",' + original[1:])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.check()
        self.inputs.write_bytes(original)
        self.media.side_effect = lambda *a, **k: (self.assets / "unexpected").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "changed"):
            self.check()
