"""Exercise the actual Linux inventory and preflight with no host devices."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


BACKEND = os.getenv("FURROS_TEST_BACKEND", "")
ESP = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
PARTUUID = "c185812f-3341-4c54-aa23-32728a429864"


@unittest.skipUnless(BACKEND and shutil.which("bwrap"), "needs FURROS_TEST_BACKEND and bwrap")
class LiveFirmware(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.cmd = [
            "bwrap", "--die-with-parent", "--unshare-all", "--new-session",
            "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "bin",
            "--symlink", "usr/lib", "lib", "--symlink", "usr/lib", "lib64",
            "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/run", "--tmpfs", "/tmp",
            "--ro-bind", str(Path(BACKEND).resolve(strict=True)), "/backend",
            "--bind", str(self.root), "/fixture", "--chdir", "/fixture",
            "--dir", "/run/archiso", "--dir", "/sys/firmware/efi/efivars",
        ]
        for name, value in {
            "/proc/cmdline": "quiet",
            "/proc/meminfo": "MemTotal: 3983168 kB\n",
            "/sys/firmware/efi/fw_platform_size": "32\n",
            "/usr/lib/grub/i386-efi/modinfo.sh": "# simulated GRUB target\n",
        }.items():
            file = self.root / Path(name).name
            file.write_text(value)
            self.cmd += ["--ro-bind", str(file), name]
        for name, body in {
            "findmnt": "echo /dev/sr0",
            "lsblk": "cat /fixture/media",
            "blockdev": "echo 42",
            "efibootmgr": (
                "echo probe >>/fixture/calls\n"
                f"printf '%s\\n' 'Boot000A* Windows HD(1,GPT,{PARTUUID},0x800,0x100)/"
                r"File(\EFI\Microsoft\Boot\bootmgfw.efi)'"
            ),
        }.items():
            file = self.root / name
            file.write_text("#!/bin/sh\nset -eu\n" + body + "\n")
            file.chmod(0o755)
            self.cmd += ["--ro-bind", str(file), "/usr/bin/" + name]

    def run_backend(self, mode, payload, fault=False):
        cmd = self.cmd.copy()
        if fault:
            cmd += ["--ro-bind", "/dev/null", "/run/furros-ia32-runtime-error"]
        return subprocess.run(cmd + ["/backend", mode], check=False, capture_output=True,
                              input=json.dumps(payload), timeout=12, text=True)

    def test_inventory_reads_entries_only_for_a_matching_disk(self):
        disk = {"type": "disk", "path": "/dev/sda", "size": 40 << 30, "ro": False}
        esp = {"type": "part", "parttype": ESP, "partuuid": PARTUUID, "ro": False,
               "path": "/dev/sda1"}
        for label, rows, failed, calls in [
            ("empty", [], False, 0), ("blank", [disk], False, 0),
            ("missing-id", [dict(disk, children=[dict(esp, partuuid="")])], False, 0),
            ("fault", [dict(disk, children=[esp])], True, 0),
            ("ok", [dict(disk, children=[esp, esp])], False, 1),
        ]:
            with self.subTest(case=label):
                (self.root / "media").write_text(json.dumps({"blockdevices": rows}))
                trace = self.root / "calls"
                trace.write_text("")
                result = self.run_backend("--scan", {"diagnostics": True, "quick": True}, failed)
                self.assertEqual(result.returncode, 0, result.stderr)
                disks = json.loads(result.stdout)["disks"]
                self.assertEqual(len(disks), len(rows))
                self.assertEqual(trace.read_text().splitlines(), ["probe"] * calls)
                if disks:
                    self.assertEqual(disks[0]["windows"], bool(calls))

    def test_memory_gate_before_firmware_probes(self):
        # The IA32 marker makes the next preflight step observable without disk access.
        for kib, reason in [
            (0, "cannot determine RAM size"),
            (576 * 1024, "not enough RAM"),
            (1536 * 1024 - 1, "not enough RAM"),
            (1536 * 1024, "IA32 EFI variable enumeration failed at boot"),
        ]:
            with self.subTest(kib=kib):
                (self.root / "meminfo").write_text(f"MemTotal: {kib} kB\nMemAvailable: 10000 kB\n")
                result = self.run_backend("--preflight", {"mode": "whole"}, True)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(reason, result.stderr)
                self.assertFalse((self.root / "calls").exists())

    def test_fault_stops_preflight_even_for_a_dedicated_disk(self):
        for mode in ("manual", "whole", "alongside"):
            with self.subTest(mode=mode):
                result = self.run_backend("--preflight", {"mode": mode}, True)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("IA32 EFI variable enumeration failed at boot", result.stderr)
