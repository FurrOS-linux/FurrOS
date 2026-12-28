"""Check the signed media, direct download aliases and stable mirror pointers."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import publish_preview
import sync_iso_mirror as mirror


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


class MirrorTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.exe = "FurrOS-Downloader-4.7-1.2.0.exe"
        self.data = {}
        for name in mirror.IMAGES:
            self.data[name + ".part2"] = b"end"
            self.data[name + ".part1"] = name.encode()
        for name in [*mirror.IMAGES, self.exe, "FurrOS-Migrate-to-4.7.sh"]:
            payload = name.encode() + b"end"
            if name not in mirror.IMAGES:
                self.data[name] = payload
            self.data[name + ".sha256"] = f"{hashlib.sha256(payload).hexdigest()}  {name}\n".encode()
            self.data[name + ".sig"] = b"test-signature"
        self.release = dict(id=14, tag_name=mirror.TAG, draft=False, prerelease=False)
        self.seal()

        def fetch(url, limit):
            part = self.data[url.rsplit("/", 1)[-1]]
            self.assertLessEqual(len(part), limit)
            return part

        def transfer(url, target, info, pin):
            self.assertEqual(info["name"], target.name)
            blob = fetch(url, info["size"])
            self.assertEqual(digest(blob), pin)
            target.write_bytes(blob)

        self.enterContext(patch.object(mirror, "fetch", fetch))
        self.enterContext(patch.object(mirror, "transfer", transfer))
        self.signature = self.enterContext(patch.object(mirror, "verify"))
        self.program = self.enterContext(patch.object(publish_preview, "verify"))
        self.media = self.enterContext(patch.object(mirror.subprocess, "run"))

    def seal(self):
        files = {k: digest(v) for k, v in self.data.items()
                 if k not in (mirror.MANIFEST, mirror.MANIFEST + ".sig")}
        payload = dict(repository=mirror.REPO, tag=mirror.TAG, release_id=14, files=files)
        self.data[mirror.MANIFEST] = json.dumps(payload).encode()
        self.data[mirror.MANIFEST + ".sig"] = b"seal-signature"
        self.release["assets"] = [dict(name=k, state="uploaded", size=len(v), digest=digest(v))
                                  for k, v in self.data.items()]

    def test_signed_stable_pair_and_programs(self):
        mirror.sync(self.root, self.release, direct=True)
        self.assertEqual(self.media.call_count, 2)
        self.assertEqual(self.program.call_count, 2)
        self.signature.assert_called_once()
        index = json.loads((self.root / "iso-current.json").read_bytes())
        direct = self.root / "releases" / mirror.TAG
        for item, name in zip(index["images"], mirror.IMAGES, strict=True):
            path = self.root / "iso" / mirror.TAG / index["revision"] / item["iso"]
            self.assertEqual(path.read_bytes(), name.encode() + b"end")
            self.assertTrue(path.samefile(direct / name))
            self.assertTrue((direct / (name + ".part1")).is_file())
        current = self.root / "releases/current.json"
        previous = current.stat().st_mtime_ns
        self.assertEqual(json.loads(current.read_bytes())["exe"], self.exe)
        mirror.sync(self.root, self.release, direct=True)
        self.assertEqual(current.stat().st_mtime_ns, previous)
        self.assertEqual(self.media.call_count, 2)
        (direct / self.exe).write_bytes(b"damaged")
        with self.assertRaises(ValueError):
            mirror.sync(self.root, self.release, direct=True)

    def test_never_select_a_draft_stale_or_unsealed_asset(self):
        for delta in [dict(tag_name="v1.0-beta.4.6-rc4"), dict(draft=True), dict(prerelease=True),
                      dict(id=18), dict(assets=self.release["assets"][:-1]),
                      dict(assets=self.release["assets"] * 2)]:
            with self.subTest(fields=tuple(delta)), self.assertRaises(ValueError):
                mirror.sync(self.root, {**self.release, **delta}, direct=True)
        changed = copy.deepcopy(self.release)
        changed["assets"][0]["digest"] = digest(b"other")
        with self.assertRaises(ValueError):
            mirror.sync(self.root, changed, direct=True)
        self.assertFalse((self.root / "iso-current.json").exists())
        self.assertFalse((self.root / "releases/current.json").exists())

    def test_missing_parts_and_broken_index_do_not_replace_the_pointer(self):
        pointer = self.root / "iso-current.json"
        mirror.sync(self.root, self.release)
        iso = json.loads(pointer.read_bytes())
        (self.root / "iso" / mirror.TAG / iso["revision"] / (mirror.IMAGES[0] + ".part1")).unlink()
        pointer.write_bytes(b"previous")
        with self.assertRaises(ValueError):
            mirror.sync(self.root, self.release, direct=True)
        self.assertEqual(pointer.read_bytes(), b"previous")
        del self.data[mirror.IMAGES[1] + ".part1"]
        self.seal()
        with self.assertRaises(ValueError):
            mirror.sync(self.root, self.release)
        self.assertEqual(pointer.read_bytes(), b"previous")

    def test_invalid_program_signature_prevents_switch(self):
        self.program.side_effect = ValueError("Invalid signature")
        with self.assertRaisesRegex(ValueError, "Invalid signature"):
            mirror.sync(self.root, self.release, direct=True)
        self.assertFalse((self.root / "iso-current.json").exists())
        self.assertFalse((self.root / "releases/current.json").exists())
