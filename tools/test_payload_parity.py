"""Run the two payload checkers on the same disposable filesystems.

This is a compatibility test only. No package is installed or executed.
"""
from pathlib import Path
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

import verify_release_payload as gate

ELF = b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00"
CHECKER = os.environ.get("FURROS_TEST_PAYLOAD")
VERSION = "1.0-beta.4.7-rc2"


@unittest.skipUnless(os.name == "posix" and CHECKER, "set FURROS_TEST_PAYLOAD on Linux")
class PayloadCompatibilityTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)
        self.root = self.work / "Live root"
        self.root.mkdir()

    def compare(self, *args, status=0):
        cmd = [*args]
        if "--iso" not in cmd:
            cmd.extend(["--root", self.root])
        if "--version" not in cmd:
            cmd.extend(["--version", VERSION])
        previous = subprocess.run([sys.executable, "-B", gate.__file__, *cmd], capture_output=True)
        current = subprocess.run([CHECKER, *cmd], capture_output=True)
        for result in (previous, current):
            self.assertEqual(result.returncode, status, result.stderr.decode(errors="replace")[-600:])
            if status:
                self.assertFalse(result.stdout)
        if not status:
            self.assertEqual(json.loads(previous.stdout), json.loads(current.stdout))

    def put(self, name, data):
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(data)
        file.chmod(0o755)
        return file

    def stage(self, version):
        def source(dest, name):
            self.put(dest, (gate.CHECKOUT / name).read_bytes().replace(b"\r\n", b"\n"))

        self.put(gate.VERSION, version.encode() + b"\n")
        label = f'VERSION_ID="{version}"\n'.encode()
        self.put("etc/os-release", label)
        self.put("usr/lib/os-release", label)
        self.put("etc/issue", f"FurrOS {version} tty1\n".encode())
        for dest in gate.BRANDING_FILES:
            source(dest, "profile/airootfs/" + dest)
        for name in (*gate.LOCALES, gate.GERMAN):
            lang = name.split("/")[3]
            po = gate.CHECKOUT / f"src/update/locale/{lang}.po"
            self.put(name, subprocess.check_output(["msgfmt", "--no-hash", "-o", "-", po]))
        mirror = "etc/pacman.d/mirrorlist"
        source(mirror, "profile/airootfs/" + mirror)
        if not gate.managed_center(version):
            return
        self.put(gate.CENTER_EXE, ELF)
        native = gate.native_session(version)
        for dest, name in gate.CENTER_SOURCES.items():
            if not native or dest not in gate.NATIVE_REPLACEMENTS:
                source(dest, name)
        if not native:
            source(gate.RELEASE_CHANNEL, "src/update-center/release_channel.py")
        self.put("etc/pacman.conf", b"[core]\nInclude = /etc/pacman.d/mirrorlist\n"
                 b"[extra]\nInclude = /etc/pacman.d/mirrorlist\n")
        if not gate.split_packages(version):
            return
        for dest, target in gate.CENTER_ALIASES.items():
            (self.root / dest).symlink_to(target)
        for name in gate.CORE_DEFAULTS:
            source(name, "packages/core/" + name)
        for dest, name in gate.SPLIT_SOURCES.items():
            if native and dest in gate.NATIVE_REPLACEMENTS:
                continue
            if native and dest.endswith("/update_journal.py"):
                name = "src/update-center/legacy_journal.py"
            source(dest, name)
        if native:
            for crate, programs in gate.NATIVE_GROUPS.items():
                stamp = gate.source_stamp(gate.CHECKOUT, crate)
                for name in programs:
                    self.put(name, ELF + Path(name).name.encode() + b" " + stamp)
        for name in (*gate.LIVE_PROGRAMS, *gate.SPLIT_PROGRAMS):
            if not (self.root / name).exists() and name not in gate.NATIVE_REPLACEMENTS:
                self.put(name, b"placeholder\n")

    def test_release_families(self):
        for suffix in ("4.3.2.1", "4.6", "4.7-rc1", "4.7", "4.7-rc2", "4.7.1", "4.10"):
            with self.subTest(suffix=suffix):
                work = tempfile.TemporaryDirectory(dir=self.work)
                self.addCleanup(work.cleanup)
                self.root = Path(work.name)
                version = "1.0-beta." + suffix
                self.stage(version)
                self.compare("--version", version, "--repository", "source")
                if not gate.managed_center(version):
                    # An older Live root has no selector. An explicit comparison to
                    # this checkout requires it even for a historical image.
                    self.compare("--version", version, "--against-checkout", status=1)
                    self.put(gate.RELEASE_CHANNEL,
                             (gate.CHECKOUT / "src/update-center/release_channel.py").read_bytes()
                             .replace(b"\r\n", b"\n"))
                self.compare("--version", version, "--against-checkout")

    def test_native_files(self):
        self.stage(VERSION)
        for name in gate.NATIVE_TOOLS:
            with self.subTest(name=name):
                path = self.root / name
                original = path.read_bytes()
                path.chmod(0o700)
                self.compare(status=1)
                path.chmod(0o755)
                path.write_bytes(original[:-64] + b"0" * 64)
                self.compare("--against-checkout", status=1)
                path.write_bytes(original)
        self.compare("--against-checkout")

    def test_invalid_or_missing_data(self):
        self.stage(VERSION)
        for args in (["--repository", "signed"], ["--require-furrboot"],
                     ["--repository-version", "1.0-beta.4.7"], ["--check-published"]):
            self.compare(*args, status=1)
        for args in (["--against-staging", "dir"], ["--native-extractor", "file"],
                     ["--repository", "test"]):
            self.compare(*args, status=2)
        for name in [gate.CENTER_EXE, *gate.CORE_DEFAULTS, gate.BRANDING_FILES[0], gate.GERMAN]:
            path = self.root / name
            original = path.read_bytes()
            path.write_bytes(b"fixture\n")
            self.compare("--against-checkout", status=1)
            path.write_bytes(original)
        for name, target in gate.CENTER_ALIASES.items():
            path = self.root / name
            path.unlink()
            path.symlink_to("/usr/local/bin/" + target)
            self.compare(status=1)
            path.unlink()
            path.symlink_to(target)
        self.compare()

    @unittest.skipUnless(all(shutil.which(x) for x in ("mksquashfs","xorriso","unsquashfs")),
                         "needs ISO and squashfs tools")
    def test_finished_image(self):
        self.stage(VERSION)
        media = self.work / "tree"
        directory = media / "arch/x86_64"
        directory.mkdir(parents=True)
        sfs = directory / "airootfs.sfs"
        subprocess.run(["mksquashfs", self.root, sfs, "-processors", "1", "-quiet", "-noappend"],
                       check=True, stdout=subprocess.DEVNULL)
        checksum = directory / "airootfs.sha512"
        checksum.write_text(gate.digest(sfs, "sha512") + "  airootfs.sfs\n")
        def pack(name):
            target = self.work / name
            subprocess.run(["xorriso", "-as", "mkisofs", "-R", "-o", target, media], check=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            return target
        iso = pack("sample.iso")
        self.compare("--iso", iso, status=1)
        self.compare("--iso", iso, "--repository", "source", "--against-checkout")
        extractor = os.environ.get("FURROS_TEST_EXTRACTOR")
        if extractor:
            self.compare("--iso", iso, "--repository", "source", "--native-extractor", extractor)
        checksum.write_text("0" * 128 + "  airootfs.sfs\n")
        self.compare("--iso", pack("wrong.iso"), "--repository", "source", status=1)
