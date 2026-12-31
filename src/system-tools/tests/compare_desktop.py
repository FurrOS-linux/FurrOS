"""Offline desktop parity checks. Never install a package or update a real profile."""

import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
REF = ROOT / "src/wallpapers"
BIN = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "src/system-tools/target")) / "debug"
PROFILES = BIN / "furros-profiles"
ASSETS = BIN / "furros-wallpaper-assets"
PY_ASSETS = REF / "furros_wallpaper_assets.py"
OLD = runpy.run_path(str(REF / "furros_profiles.py"))
NAMES = OLD["PROFILES"]
VIDEO = "anim-check.mp4"
GOOD = {"size": 6, "sha256": hashlib.sha256(b"result").hexdigest()}


def files(folder):
    return {f.relative_to(folder): (f.read_bytes(), f.stat().st_mode & 0o777)
            for f in folder.rglob("*") if f.is_file()}


def run(args, cwd, **env):
    return subprocess.run(args, cwd=cwd, env={**os.environ, **env}, text=True,
                          capture_output=True, timeout=12)


class Profiles(unittest.TestCase):
    def test_plans(self):
        for desktop in NAMES:
            with self.subTest(id=desktop["id"]):
                result = run([PROFILES, "--packages", desktop["id"]], ROOT)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout), OLD["packages_for"](desktop))
        for name in ("console", "missing"):
            self.assertEqual(run([PROFILES, "--packages", name], ROOT).returncode, 2)

    def test_session_files(self):
        for desktop in NAMES:
            with self.subTest(id=desktop["id"]):
                result = run([PROFILES, "--verify-session", desktop["id"]], ROOT)
                self.assertEqual(result.returncode == 0, OLD["has_session"](Path("/"), desktop))

    @unittest.skipUnless(Path("/usr/share/furros/skel").is_dir()
                         and Path("/etc/xdg/awesome/rc.lua").is_file(), "needs the staged skel and Awesome")
    def test_templates(self):
        for desktop in NAMES:
            with self.subTest(id=desktop["id"]), tempfile.TemporaryDirectory() as folder:
                reference, actual = Path(folder) / "old", Path(folder) / "new"
                for _ in range(2):
                    kept = OLD["install_templates"](Path("/"), reference, desktop)
                    result = run([PROFILES, "--install-templates", desktop["id"], actual], folder)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(json.loads(result.stdout), kept)
                    self.assertEqual(files(reference), files(actual))


class Wallpaper(unittest.TestCase):
    def test_help(self):
        for args in (["--help"], [], ["p"], ["m", "f"], ["m", "f", "d", "extra"]):
            before = run([sys.executable, "-I", PY_ASSETS, *args], ROOT)
            after = run([ASSETS, *args], ROOT)
            for field in ("returncode", "stdout", "stderr"):
                val = getattr(before, field)
                if isinstance(val, str):
                    val = val.replace(PY_ASSETS.name, ASSETS.name)
                self.assertEqual(getattr(after, field), val, args)

    def test_unicode_paths(self):
        for name in ("/a.mp4", '/Путь с "кавычками"/a#b?,c+123%.mp4', "/dir ' x/_.-~.mp4"):
            quoted = run([ASSETS, "--json-string", name], ROOT)
            self.assertEqual(quoted.stdout.strip(), json.dumps(name, ensure_ascii=False))
            playlist = run([ASSETS, "--plasma-video", name], ROOT)
            expected = [{"filename": Path(name).as_uri(), "enabled": True, "loop": True}]
            self.assertEqual(playlist.stdout.strip(), json.dumps(json.dumps(expected)))

    def test_selected_file_and_mirror_order(self):
        mirrors = ["https://gone.test/dir", "https://wrong.test", "https://ok.test/files/"]
        for sources, meta, initial, code, calls in (
            (mirrors, GOOD, None, 0, 3),
            (mirrors, GOOD, b"result", 0, 0),
            (mirrors, GOOD, b"broken", 0, 3),
            (mirrors[:2], GOOD, b"broken", 1, 2),
            ([], GOOD, b"result", 0, 0),
            ([], GOOD, None, 1, 0),
            (["http://wrong.test", *mirrors], GOOD, None, 1, 0),
            (["https://example.org?q=x"], GOOD, None, 1, 0),
            (mirrors, {**GOOD, "size": True}, None, 1, 0),
            (mirrors, {**GOOD, "size": 0}, None, 1, 0),
            (mirrors, {"size": 6}, None, 1, 0),
            (mirrors, {**GOOD, "sha256": "0" * 64}, b"broken", 1, 3),
        ):
            with self.subTest(sources=sources, meta=meta, initial=initial):
                results = []
                for command in ([sys.executable, "-I", PY_ASSETS], [ASSETS]):
                    with tempfile.TemporaryDirectory() as folder:
                        root = Path(folder)
                        mock = root / "curl"
                        mock.write_text("""#!/usr/bin/python3
import sys
from pathlib import Path
with open("calls", "a") as out:
    print(sys.argv[-1],file=out)
if "gone.test" in sys.argv[-1]:
    sys.exit(22)
path = Path(sys.argv[sys.argv.index("--output")+1])
path.write_bytes(b"result" if "ok.test" in sys.argv[-1] else b"broken")
""")
                        mock.chmod(0o755)
                        (root / "calls").touch()
                        (root / "list").write_text(json.dumps({"mirrors": sources, "videos": {VIDEO: meta}}))
                        dest = root / "cache" / "output file.mp4"
                        if initial:
                            dest.parent.mkdir()
                            dest.write_bytes(initial)
                        result = run([*command, "list", VIDEO, dest], folder, PATH=folder)
                        self.assertEqual(result.returncode, code, result.stderr)
                        self.assertEqual(len((root / "calls").read_text().splitlines()), calls)
                        self.assertFalse(list(dest.parent.glob("*.part")))
                        self.assertEqual(dest.read_bytes() if dest.exists() else None,
                                         initial if code else b"result")
                        results.append((result.stdout, result.stderr, files(root)))
                self.assertEqual(*results)


if __name__ == "__main__":
    unittest.main()
