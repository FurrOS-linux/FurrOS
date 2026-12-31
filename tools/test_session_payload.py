from pathlib import Path
import tempfile
import unittest

import verify_release_payload as gate


class SessionPayloadTests(unittest.TestCase):
    def setUp(self):
        stamp = gate.session_build_id(gate.CHECKOUT)
        header = b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00"
        self.live = {name: header + Path(name).name.encode() + b" " + stamp
                     for name in gate.SESSION_TOOLS}

    def test_old_releases_keep_their_script_checks(self):
        for suffix in ("", "-rc1", "-rc1+test"):
            self.assertFalse(gate.native_session("1.0-beta.4.7" + suffix))
        for suffix in ("-rc2", "-rc2+test", "-rc3", ".1"):
            self.assertTrue(gate.native_session("1.0-beta.4.7" + suffix))

    def test_live_and_checkout(self):
        gate.verify_session_tools(self.live)
        gate.verify_session_tools(self.live, gate.CHECKOUT)
        for name in self.live:
            with self.subTest(file=name), self.assertRaises(ValueError):
                gate.verify_session_tools({**self.live, name: b"old script"})

    def test_rejects_mixed_and_obsolete_session_builds(self):
        old = {name: data[:-64] + b"0" * 64 for name, data in self.live.items()}
        for name in old:
            with self.subTest(file=name), self.assertRaisesRegex(ValueError, "Inconsistent"):
                gate.verify_session_tools({**self.live, name: old[name]})
        with self.assertRaisesRegex(ValueError, "Unexpected session build"):
            gate.verify_session_tools(old, gate.CHECKOUT)

    def test_rejects_swapped_programs(self):
        first, second = gate.SESSION_TOOLS[:2]
        with self.assertRaisesRegex(ValueError, "Unexpected session build"):
            gate.verify_session_tools({**self.live, first: self.live[second]})

    def test_all_native_groups_are_required_in_the_correct_package(self):
        from staged_packages import manifests
        packages = manifests()
        live = {}
        for crate, programs in gate.NATIVE_GROUPS.items():
            stamp = gate.source_stamp(gate.CHECKOUT, crate)
            for path in programs:
                header = b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00"
                live[path] = header + Path(path).name.encode() + b" " + stamp
                self.assertIn(gate.payload_owner(path, packages), packages)
        for old, new in gate.NATIVE_REPLACEMENTS.items():
            self.assertIn(new, live)
            self.assertEqual(gate.payload_owner(old, packages), gate.payload_owner(new, packages))
        gate.verify_native_tools(live, gate.CHECKOUT)
        for name in live:
            with self.subTest(name=name), self.assertRaises(ValueError):
                gate.verify_native_tools({**live, name: b"old script"})
            with self.subTest(name=name), self.assertRaises(ValueError):
                gate.verify_native_tools({**live, name: live[name][:-64] + b"0" * 64}, gate.CHECKOUT)

    def test_no_script_substitution_or_mode_loss(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in (*gate.LIVE_PROGRAMS, *gate.SPLIT_PROGRAMS, *gate.NATIVE_TOOLS):
                if name in gate.NATIVE_REPLACEMENTS:
                    continue
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"fixture")
                path.chmod(0o755)
            gate.verify_live_modes(root, split=True, native=True)
            for name in gate.NATIVE_TOOLS:
                path = root / name
                path.chmod(0o644)
                with self.subTest(file=name), self.assertRaisesRegex(ValueError, "executable mode"):
                    gate.verify_live_modes(root, split=True, native=True)
                path.unlink()
                path.symlink_to(root / gate.CENTER_EXE)
                with self.assertRaisesRegex(ValueError, "executable mode"):
                    gate.verify_live_modes(root, split=True, native=True)
                path.unlink()
                path.write_bytes(b"fixture")
                path.chmod(0o755)

    def test_inputs_include_the_shared_language_module(self):
        import shutil
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("session-tools", "furros-locale"):
                shutil.copytree(gate.CHECKOUT / "src" / name, root / "src" / name,
                                ignore=shutil.ignore_patterns("target"))
            for name in ("native_stamp.rs", "native_version.rs"):
                shutil.copyfile(gate.CHECKOUT / "src" / name, root / "src" / name)
            path = root / "src/furros-locale/src/lib.rs"
            path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
            gate.verify_session_tools(self.live, root)
            path.write_bytes(path.read_bytes() + b"\n// changed\n")
            with self.assertRaisesRegex(ValueError, "Unexpected session build"):
                gate.verify_session_tools(self.live, root)
