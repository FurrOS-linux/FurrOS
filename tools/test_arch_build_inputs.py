from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import arch_build_inputs as arch


class Inputs(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.src = self.work / "input.tar"
        self.dest = self.work / "output"
        self.dest.mkdir()
        self.pins = {"furros.db": sha256(b"database").hexdigest()}

    def write(self, names, symlink=False):
        with tarfile.open(self.src, "w") as archive:
            for name in names:
                item = tarfile.TarInfo(name)
                if symlink:
                    item.type = tarfile.SYMTYPE
                    item.linkname = "../outside"
                else:
                    item.size = len(b"database")
                archive.addfile(item, BytesIO(b"database"))

    def test_exact_bytes_only(self):
        self.write(["./furros.db"])
        arch.unpack(self.src, self.dest, self.pins)
        self.assertEqual((self.dest / "furros.db").read_bytes(), b"database")

    def test_unsafe_incomplete_and_duplicate_archives(self):
        for names, link in [([], False), (["../outside"], False), (["furros.db"], True),
                            (["furros.db", "./furros.db"], False)]:
            with self.subTest(names=names), self.assertRaises(ValueError):
                self.write(names, link)
                arch.unpack(self.src, self.dest, self.pins)
        self.assertFalse((self.work / "outside").exists())

    def test_modified_bytes_rejected(self):
        self.write(["furros.db"])
        with self.assertRaisesRegex(ValueError, "digest"):
            arch.unpack(self.src, self.dest, {"furros.db": "0" * 64})

    def test_no_unsigned_fallback_for_release_builds(self):
        for edition in ("lite", "offline"):
            dest = self.work / edition
            with patch.object(arch.subprocess, "run") as curl:
                curl.return_value.returncode = 22
                with self.assertRaisesRegex(RuntimeError, "verified copy"):
                    arch.prepare(edition, dest)
                self.assertEqual(curl.call_count, 8 if edition == "offline" else 4)
                for call in curl.call_args_list:
                    self.assertIn(f"/{arch.feeds.channel.preview_tag()}/", call.args[0][-3])
            self.assertFalse(dest.exists())

    def test_interleaved_ranges_pinned_and_retried(self):
        data = bytes(range(37))
        urls = ["https://one", "https://two", "https://three"]
        starts = set()

        def run(args, **kwargs):
            from subprocess import CompletedProcess
            self.assertIn("--proto-redir", args)
            self.assertIn("--max-filesize", args)
            start, end = map(int, args[args.index("--range") + 1].split("-"))
            target = Path(args[-1])
            if not target.name.startswith("probe-"):
                starts.add(start)
            block = data[start:end + 1]
            target.write_bytes(block)
            header = f"206 bytes {start}-{end}/{len(data)}".encode()
            if target.name.startswith("probe-"):
                return CompletedProcess(args, 0, stdout=header)
            if args[-3] == urls[0]:
                if start == 0:
                    header = b"200 "
                else:
                    target.write_bytes(block[:-1])
            if args[-3] == urls[1] and start == 4:
                header = b"206 bytes 0-3/37"
            return CompletedProcess(args, 0, stdout=header)

        out = self.dest / "archive"
        with patch.object(arch, "BLOCK_SIZE", 4), patch.object(arch.subprocess, "run", run):
            arch.fetch("archive", sha256(data).hexdigest(), urls, out, None, len(data))
        self.assertEqual(starts, set(range(0, len(data), 4)))
        self.assertEqual(out.read_bytes(), data)
        self.assertEqual(list(self.dest.iterdir()), [out])

    def test_damaged_block_never_used_as_complete_download(self):
        data = b"1234567890"
        out = self.dest / "archive"

        def run(args, **kwargs):
            from subprocess import CompletedProcess
            if "--range" in args:
                bounds = args[args.index("--range") + 1]
                start, end = map(int, bounds.split("-"))
                Path(args[-1]).write_bytes(b"X" * (end - start + 1))
                return CompletedProcess(args, 0, stdout=f"206 bytes {bounds}/{len(data)}".encode())
            Path(args[-1]).write_bytes(data)
            return CompletedProcess(args, 0)

        with patch.object(arch, "BLOCK_SIZE", 3), patch.object(arch.subprocess, "run", run):
            with self.assertRaisesRegex(RuntimeError, "checksum"):
                arch.fetch_blocks(["https://one"], len(data), out, sha256(data).hexdigest())
            self.assertFalse(out.exists())
            with self.assertRaisesRegex(RuntimeError, "verified copy"):
                arch.fetch("archive", "0" * 64, ["https://one"], out, None, len(data))
            self.assertEqual(list(self.dest.iterdir()), [])
            arch.fetch("archive", sha256(data).hexdigest(), ["https://one"], out, None, len(data))
            self.assertEqual(out.read_bytes(), data)

    def test_slow_mirror_recovers_a_single_block(self):
        primary = ["https://a", "https://b"]
        secondary = ["https://slow"]
        with patch.object(arch, "get_range", side_effect=[False, False, True]) as get:
            path = arch.download_block(self.dest, (primary, secondary), 3 * arch.BLOCK_SIZE, 1)
        self.assertEqual(path, self.dest / "1")
        self.assertEqual([call.args[0] for call in get.call_args_list], [primary[1], primary[0], secondary[0]])
        for call in get.call_args_list:
            self.assertEqual(call.args[2:4], (arch.BLOCK_SIZE, 2 * arch.BLOCK_SIZE - 1))

    def test_wrong_cached_length_fails_before_unpack(self):
        self.src.write_bytes(b"short")
        with self.assertRaisesRegex(ValueError, "size"):
            arch.fetch(self.src.name, sha256(b"short").hexdigest(), [], self.dest / "cached", self.work, 10)

    def test_drivers_use_the_same_candidate_as_the_iso(self):
        with patch.object(arch.subprocess, "run") as curl:
            curl.return_value.returncode = 22
            with self.assertRaisesRegex(RuntimeError, "verified copy"):
                arch.prepare("drivers", self.work / "drivers")
            sources = [call.args[0][-3].rsplit("/", 1)[0] for call in curl.call_args_list]
            self.assertEqual(sources, arch.feeds.channel.urls("arch"))

    def test_checked_in_manifests(self):
        expected = arch.feeds.expected_assets(arch.feeds.channel.preview_tag())
        self.assertEqual(len([n for n in expected if n.endswith(".tar")]), 2)
        self.assertEqual(len(arch.drivers(expected)), 3)
        self.assertEqual(len(expected), 43)

    @unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "requires Bash")
    def test_stage_rejects_missing_or_different_x11_library_paths(self):
        source = self.work / "source"
        (source / "profile/airootfs").mkdir(parents=True)
        (source / "VERSION").write_text("1.0-beta.4.7\n", encoding="ascii")
        probe = self.work / "pkg-config"
        probe.write_text(
            '#!/bin/sh\n'
            '[ "$1" = --variable=libdir ] || exit 2\n'
            'if [ "$2" != "$MODULE" ]; then echo /usr/lib; exit 0; fi\n'
            '[ "$DIR" != missing ] || exit 1\n'
            'echo "$DIR"\n', encoding="ascii")
        probe.chmod(0o755)
        output = self.work / "stage"
        for module, directory in (("x11-xcb", "missing"), ("xpresent", ""), ("xt", "/opt/lib")):
            with self.subTest(module=module):
                result = subprocess.run(
                    ["bash", Path(__file__).with_name("build.sh"), source, output],
                    env={"PATH": str(self.work) + os.pathsep + os.environ["PATH"],
                         "FURROS_STAGE_PACKAGES": "1", "MODULE": module, "DIR": directory},
                    text=True, capture_output=True, timeout=15)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"pkg-config for {module}.", result.stderr)
                self.assertFalse(output.exists())

    @unittest.skipUnless(os.name == "posix" and shutil.which("rustc"), "requires a Linux Rust toolchain")
    def test_rust_source_paths_do_not_depend_on_the_workspace(self):
        prefix = json.loads(arch.feeds.ARCH_INPUTS.read_bytes())["rust_source_prefix"]
        wrapper = Path(__file__).with_name("arch-rustc.sh")
        for folder in ("a", "second temporary build"):
            target = self.work / folder
            target.mkdir()
            generated = target / "bindings.rs"
            generated.write_text('fn main() { println!("{}", file!()); }', encoding="utf-8")
            output = target / "test"
            env = dict(os.environ, FURROS_RUST_TARGET=str(target),
                       FURROS_RUST_SOURCE_PREFIX=prefix, FURROS_RUST_WRAPPER="")
            subprocess.run(["bash", str(wrapper), "rustc", str(generated), "-o", str(output)],
                           env=env, check=True)
            self.assertEqual(subprocess.check_output([output], text=True).strip(), f"{prefix}/bindings.rs")
            self.assertNotIn(os.fsencode(target), output.read_bytes())

    @unittest.skipUnless(os.name == "posix" and shutil.which("rustc"), "requires a Linux Rust toolchain")
    def test_dependency_paths_match_signed_control_center(self):
        wrapper = Path(__file__).with_name("arch-rustc.sh")
        for custom_cache in (False, True):
            root = self.work / ("ci home" if custom_cache else "build home")
            cargo = root / ("custom cargo" if custom_cache else ".cargo")
            source = cargo / "registry/src/example-1.0/main.rs"
            source.parent.mkdir(parents=True)
            source.write_text('fn main() { println!("{}", file!()); }', encoding="utf-8")
            env = dict(os.environ, HOME=str(root), FURROS_RUST_TARGET=str(root / "target"),
                       FURROS_RUST_SOURCE_PREFIX="/usr/src/furros/target", FURROS_RUST_WRAPPER="")
            env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
            env.pop("CARGO_HOME", None)
            if custom_cache:
                env["CARGO_HOME"] = f"{cargo}/"
            output = root / "test"
            subprocess.run(["bash", str(wrapper), "rustc", str(source), "-o", str(output)],
                           env=env, check=True)
            self.assertEqual(subprocess.check_output([output], text=True).strip(),
                             "/home/builder/.cargo/registry/src/example-1.0/main.rs")
            self.assertNotIn(os.fsencode(root), output.read_bytes())
