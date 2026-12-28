from pathlib import Path
import copy
import io
import json
import tempfile
import unittest
from unittest.mock import patch

import arch_release as release
import release_signing_ssh as service
import sign_release_bundle as signing


def listing(edition):
    files = {f: "0" * 64 for f in release.feeds.PACMAN}
    names = release.SHARED | (release.DRIVERS if edition == "offline" else set())
    for name in sorted(names):
        if name.startswith("furros-"):
            meta = json.loads((release.feeds.HERE.parent / "packages/staged" / (name + ".json")).read_bytes())
            version = f"{meta['pkgver']}-{meta['pkgrel']}"
        elif name in release.cachy.PACKAGES:
            version = release.cachy.version()
        else:
            version = "1.2-3"
        filename = f"{name}-{version}-x86_64.pkg.tar.zst"
        files[filename] = "1" * 64
        files[filename + ".sig"] = "2" * 64
    return {"size": 42, "files": files, "sha256": "3" * 64}


class ArchReleaseTest(unittest.TestCase):
    def setUp(self):
        self.data = {"tag": release.TAG, **{ed: listing(ed) for ed in release.EDITIONS}}

    def test_only_indexes_may_differ(self):
        for name in release.INDEXES:
            self.data["offline"]["files"][name] = "9" * 64
        self.assertEqual(release.validate(self.data), self.data)
        for name in set(self.data["lite"]["files"]) - release.INDEXES:
            with self.subTest(name=name), self.assertRaises(ValueError):
                invalid = copy.deepcopy(self.data)
                invalid["offline"]["files"][name] = "a" * 64
                release.validate(invalid)

    def test_signature_and_driver_requirements(self):
        lite, full = (self.data[edition]["files"] for edition in release.EDITIONS)
        for ed, files in [("lite", full), ("offline", lite), ("other", lite)]:
            with self.assertRaises(ValueError):
                release.check_names(ed, files)
        for name in full:
            with self.subTest(name=name), self.assertRaises(ValueError):
                release.check_names("offline", set(full) - {name})
        with self.assertRaisesRegex(ValueError, "NVIDIA"):
            release.check_names("offline", [n.replace("dkms-1.2-", "dkms-1.3-") for n in full])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            release.check_names("lite", set(lite) | {"furrboot-1.0-2-any.pkg.tar.zst" + ext for ext in ("", ".sig")})
        with self.assertRaisesRegex(ValueError, "Wrong revision"):
            release.check_names("lite", ["furros-core-1-2-any.pkg.tar.zst" + (".sig" if n.endswith(".sig") else "")
                                         if n.startswith("furros-core-") else n for n in lite])

    def test_cachyos_kernel_and_headers_belong_to_this_recipe(self):
        for edition in release.EDITIONS:
            files = self.data[edition]["files"]
            for name in release.cachy.expected_names():
                for wrong in (name.replace("-x86_64", "-any"), name.replace(release.cachy.version(), "0.1-9")):
                    with self.subTest(wrong=wrong), self.assertRaisesRegex(ValueError, "CachyOS"):
                        release.check_names(edition, [n.replace(name, wrong) for n in files])

    def test_no_partial_output(self):
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "ready"
            with patch.object(release, "write_archive", side_effect=[self.data["lite"], ValueError("invalid")]):
                with self.assertRaisesRegex(ValueError, "invalid"):
                    release.stage(None, None, out)
            self.assertFalse(out.exists())

    def test_tag_size_and_digest(self):
        for key, value in [("size", True), ("size", 0), ("size", 2**31 + 1), ("sha256", "bad")]:
            with self.assertRaises(ValueError):
                invalid = copy.deepcopy(self.data)
                invalid["lite"][key] = value
                release.validate(invalid)
        self.data["tag"] = "v1.0-beta.4.6"
        with self.assertRaises(ValueError):
            release.validate(self.data)


class ApprovedInputsTest(unittest.TestCase):
    def test_review_checks_manifest_role_and_bytes(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            manifest = root / signing.MANIFEST
            items = []
            for name, role in signing.FILES.items():
                target = root / name
                target.write_bytes(name.encode())
                items.append(dict(name=name, role=role, sha256=signing.sha256(target)))
            manifest.write_bytes(json.dumps({"artifacts": items}).encode())
            digest = signing.sha256(manifest)
            self.assertEqual(signing.load_request(root, digest), items)
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                signing.load_request(root, "1" * 64)
            items[0]["role"] = "iso"
            manifest.write_bytes(json.dumps({"artifacts": items}).encode())
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                signing.load_request(root, signing.sha256(manifest))
            items[0]["role"] = "repo"
            manifest.write_bytes(json.dumps({"artifacts": items}).encode())
            (root / "furros.db").write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                signing.load_request(root, digest)

    def test_ssh_scope_without_signing(self):
        def message(name, role):
            item = dict(name=name, role=role, sha256="1" * 64)
            body = json.dumps(dict(commit="a" * 40, artifacts=[item], size=1))
            return io.BytesIO(body.encode() + b"\n")

        with tempfile.TemporaryDirectory() as td, patch.object(service, "BASE", Path(td)):
            for name, role in signing.FILES.items():
                with self.assertRaisesRegex(ValueError, "Truncated"):
                    service.main(message(name, role))
            for name in listing("lite")["files"]:
                if name.startswith(("furros-", "furrboot-")) and name.endswith(".zst"):
                    with self.assertRaisesRegex(ValueError, "Truncated"):
                        service.main(message(name, "repo"))
            for name in ["FurrOS-Migrate-to-4.8.sh", "FurrOS-arbitrary.sh", "FurrOS-4.7.iso"]:
                with self.assertRaisesRegex(ValueError, "outside"):
                    service.main(message(name, "iso"))


if __name__ == "__main__":
    unittest.main()
