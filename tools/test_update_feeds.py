from copy import deepcopy
from pathlib import Path
import tempfile
import unittest

import update_feeds as feeds


class NativeUpdates(unittest.TestCase):
    def test_only_one_cleartext_separator_may_differ(self):
        release = b"Origin: FurrOS\nVersion: 1.0-beta.4.6\n"
        for inline in (release, release + b"\n"):
            feeds.check_release_text(release, inline)
        for changed in (release[:-1], release + b"\n\n", release + b"X: 1\n",
                        release.replace(b"4.6", b"4.5"), release.replace(b"\n", b"\r\n")):
            with self.assertRaises(ValueError):
                feeds.check_release_text(release, changed)

    def setUp(self):
        arch = set(feeds.PACMAN)
        ubuntu = set(feeds.APT)
        for package in feeds.ARCH:
            path = f"{package}-1.0.r202612190000-1-x86_64.pkg.tar.zst"
            arch.update({path, path + ".sig"})
        for package in feeds.BASE:
            ubuntu.add(f"{package}_1.0.202612190000_all.deb")
        self.tag = feeds.channel.preview_tag()
        self.data = {"tag": self.tag, "arch": dict.fromkeys(arch, "a" * 64),
                     "ubuntu": dict.fromkeys(ubuntu, "b" * 64)}

    def test_asset_contract(self):
        assets = feeds.pins(self.data, self.tag)
        self.assertEqual(len(assets), 41)
        self.assertEqual(assets["InRelease"], "sha256:" + "b" * 64)
        self.assertEqual(assets["furros.db.sig"], "sha256:" + "a" * 64)
        self.assertEqual(self.tag, feeds.channel.urls("ubuntu")[-1].split("/")[-1])

    def test_new_arch_feed_requires_all_wallpaper_players(self):
        names = set(self.data["arch"])
        with self.assertRaisesRegex(ValueError, "Unexpected arch package set"):
            feeds.check_names("arch", names, require_wallpaper_players=True)
        for filename in ("plasma6-wallpapers-smart-video-wallpaper-reborn-2.16.0-2-x86_64.pkg.tar.zst",
                         "mpvpaper-1.9-2-x86_64.pkg.tar.zst",
                         "xwinwrap-git-r20.539fc47-2-x86_64.pkg.tar.zst"):
            names.update((filename, filename + ".sig"))
        feeds.check_names("arch", names, require_wallpaper_players=True)
        names.difference_update((filename, filename + ".sig"))
        with self.assertRaisesRegex(ValueError, "Unexpected arch package set"):
            feeds.check_names("arch", names)

    def test_reject_incomplete_or_cross_channel_publication(self):
        for base in ["arch", "ubuntu"]:
            for name in self.data[base]:
                data = deepcopy(self.data)
                del data[base][name]
                with self.assertRaises(ValueError):
                    feeds.pins(data, self.tag)
        for name in ["malware.exe", "../a.deb", "furros.db", "dummy_1.0.202612190000_all.deb"]:
            data = deepcopy(self.data)
            data["ubuntu"][name] = "b" * 64
            with self.assertRaises(ValueError):
                feeds.pins(data, self.tag)
        with self.assertRaises(ValueError):
            feeds.pins(self.data, "v1.0-beta.4.5")
        data = deepcopy(self.data)
        data["arch"]["furros.db"] = "0" * 63
        with self.assertRaises(ValueError):
            feeds.pins(data, self.tag)

    def test_reject_symlinks_and_partial_feeds_before_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            arch, ubuntu = root / "arch", root / "ubuntu"
            for base in [arch, ubuntu]:
                base.mkdir()
                for name in self.data[base.name]:
                    (base / name).write_bytes(b"fixture")
            stage = root / "stage"
            (arch / "furros.db").unlink()
            with self.assertRaises(ValueError):
                feeds.stage(arch, ubuntu, stage)
            self.assertFalse(stage.exists())
            try:
                (arch / "furros.db").symlink_to("furros.files")
            except OSError:
                return  # Unprivileged Windows cannot always create symlinks.
            with self.assertRaises(ValueError):
                feeds.stage(arch, ubuntu, stage)
            self.assertFalse(stage.exists())
