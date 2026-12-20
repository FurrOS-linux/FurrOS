from functools import partial
import hashlib
from http.client import HTTPConnection
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import tempfile
import threading
import unittest

import verify_update_mirrors as mirror


class FixtureServer(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.server.always_send:
            del self.headers["If-Modified-Since"]
        super().do_GET()

    def send_header(self, key, value):
        if self.server.omit_modified and key.lower() == "last-modified":
            return
        super().send_header(key, value)


class UpdateMirror(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.pins = json.loads(mirror.feeds.MANIFEST.read_bytes())
        mirror.feeds.pins(cls.pins, mirror.channel.preview_tag())

    def test_complete_channels(self):
        checks = list(mirror.checks(self.pins))
        self.assertEqual(len(checks), 45)
        self.assertTrue(all(path.startswith(f"/repo/{mirror.channel.TARGET}/") for path, _, _ in checks))
        self.assertEqual({Path(p).name for p, _, cond in checks if cond}, set(mirror.INDEXES))
        self.assertEqual(len(list(mirror.checks(self.pins, metadata_only=True))), 16)
        for previous in mirror.ROLLOUTS:
            checks = list(mirror.checks(self.pins, rollout=previous))
            prefixes = {"/repo/x86_64/"}
            if previous != "rolling":
                prefixes.add(f"/repo/{previous}/x86_64/")
            self.assertEqual(len(checks), 32 * len(prefixes))
            for prefix in prefixes:
                probe = [(path.removeprefix(prefix), digest, cond) for path, digest, cond in checks
                         if path.startswith(prefix)]
                self.assertEqual({name: digest for name, digest, cond in probe if not cond}, self.pins["arch"])
                self.assertEqual({name for name, _, cond in probe if cond}, set(mirror.INDEXES))
        with self.assertRaises(ValueError):
            list(mirror.checks(self.pins, rollout="../outside"))

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.file = Path(tmp.name) / "furros.db"
        self.file.write_bytes(b"new catalog")
        os.utime(self.file, (1, 1))
        self.digest = hashlib.sha256(self.file.read_bytes()).hexdigest()
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), partial(FixtureServer, directory=tmp.name))
        self.server.always_send = False
        self.server.omit_modified = False
        worker = threading.Thread(target=self.server.serve_forever, args=(.02,), daemon=True)
        worker.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(worker.join)
        self.addCleanup(self.server.shutdown)
        self.client = HTTPConnection(*self.server.server_address, timeout=5)
        self.addCleanup(self.client.close)

    def test_cached_install_does_not_mix_db_and_signature(self):
        mirror.check_file(self.client, "/furros.db", self.digest)
        with self.assertRaisesRegex(ValueError, "304"):
            mirror.check_file(self.client, "/furros.db", self.digest, conditional=True)
        self.server.always_send = True
        with self.assertRaisesRegex(ValueError, "Last-Modified"):
            mirror.check_file(self.client, "/furros.db", self.digest, conditional=True)
        self.server.omit_modified = True
        mirror.check_file(self.client, "/furros.db", self.digest, conditional=True)

    def test_rollout_checks_the_second_update(self):
        previous = "1.0-beta.4.2"
        origin = self.file.parent / "repo"
        first = origin / previous / "x86_64"
        first.mkdir(parents=True)
        self.server.always_send = True
        self.server.omit_modified = True
        for name in mirror.feeds.PACMAN:
            (first / name).write_bytes(self.file.read_bytes())
        manifest = {**self.pins, "arch": dict.fromkeys(self.pins["arch"], self.digest)}
        with self.assertRaisesRegex(ValueError, "/repo/x86_64/.*404"):
            mirror.verify(self.client, manifest, rollout=previous, metadata_only=True)

    def test_rejects_bad_bytes_and_missing_signature(self):
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            mirror.check_file(self.client, "/furros.db", "0" * 64)
        with self.assertRaisesRegex(ValueError, "404"):
            mirror.check_file(self.client, "/furros.db.sig", self.digest)


if __name__ == "__main__":
    unittest.main()
