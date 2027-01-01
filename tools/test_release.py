import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import qemu_smoke
import stage_preview
import release_downloads as downloads


class DownloadTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.name = "example.iso"

    def part(self, number):
        path = self.folder / f"{self.name}.part{number}"
        path.write_bytes(bytes([number]))
        return path

    def test_r4_download_links(self):
        version = "1.0-beta.4.3.2.1"
        with patch.object(downloads, "verify", return_value=[self.folder / "test.iso.preview.part1"]) as verify:
            table = downloads.table(self.folder, version, "keyring", preview=True)
            verify.assert_called_once_with(self.folder, f"furros-offline-{version}-x86_64.iso", "keyring", True)
            self.assertIn(f"/download/v{version}-r4/", table)
            self.assertNotIn("Lite", table)

    def test_ubuntu_split_requires_exact_count(self):
        image = "furros-ubuntu-1.0-beta.4.5-x86_64.iso"
        files = [self.folder / f"{image}.ubuntu.part{i}-of-2" for i in (1, 2)]
        files[0].write_bytes(b"a")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, image, True)
        files[1].write_bytes(b"b")
        self.assertEqual(downloads.parts(self.folder, image, True), files)
        files[1].rename(self.folder / f"{image}.ubuntu.part2-of-3")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, image, True)

    def test_ci_parts_are_accepted_by_the_release_reader(self):
        for prefix in ("furros", "furros-offline", "furros-ubuntu"):
            for version in ("1.0-beta.4.6", "1.0-beta.4.7", "1.0-beta.4.7-rc2", "1.0-beta5"):
                name = f"{prefix}-{version}-x86_64.iso"
                with self.subTest(name=name):
                    image = self.folder / name
                    image.write_bytes(b"ISO")
                    checksum = hashlib.sha256(b"ISO").hexdigest()
                    self.folder.joinpath(name + ".sha256").write_text(f"{checksum}  {name}\n")
                    stage = self.folder / (name + ".stage")
                    stage_preview.build_parts(stage, [image])
                    parts = downloads.parts(stage, name, preview=version == "1.0-beta.4.6")
                    self.assertEqual([p.read_bytes() for p in parts], [b"ISO"])
                    self.assertFalse((stage / (name + ".sig")).exists())

    def test_preview_split_roundtrip(self):
        for prefix in ("furros", "furros-offline", "furros-ubuntu"):
            name = f"{prefix}-{stage_preview.VERSION}-x86_64.iso"
            image = self.folder / name
            image.write_bytes(b"0123456789")
            digest = hashlib.sha256(image.read_bytes()).hexdigest()
            image.with_suffix(".iso.sha256").write_text(f"{digest}  {name}")
            image.with_suffix(".iso.sig").write_bytes(b"test")
            stage = self.folder / prefix
            stage.mkdir()
            stage_preview.split(image, stage, 4)
            pieces = downloads.parts(stage, name, True)
            self.assertEqual([x.stat().st_size for x in pieces], [4, 4, 2])
            self.assertEqual(stage_preview.piece_hashes(pieces, 4),
                             [hashlib.sha256(x.read_bytes()).hexdigest() for x in pieces])
            with self.assertRaises(ValueError):
                stage_preview.piece_hashes(pieces[::-1], 4)
            self.assertEqual(b"".join(x.read_bytes() for x in pieces), image.read_bytes())
            self.assertEqual(len(list(stage.glob("*.sha256"))), 1)
            self.assertTrue((stage / (name + ".sig")).exists())

    def test_sample_at_part_boundary_reads_only_verified_bytes(self):
        data = bytes(range(251)) * 640
        parts = [self.folder / str(i) for i in range(3)]
        chunk_size = 54_000
        for i, path in enumerate(parts):
            path.write_bytes(data[i * chunk_size:(i+1) * chunk_size])
        samples = stage_preview.range_samples(parts, len(data), chunk_size)
        self.assertEqual(len({offset for offset, _ in samples}), 3)
        for offset, digest in samples:
            self.assertEqual(digest, hashlib.sha256(data[offset:offset+4096]).hexdigest())

    def test_preview_rejects_bad_hash_without_publishing(self):
        name = f"furros-{stage_preview.VERSION}-x86_64.iso"
        image = self.folder / name
        image.write_bytes(b"changed")
        image.with_suffix(".iso.sha256").write_text("0" * 64 + "  " + name)
        dest = self.folder / "result"
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            stage_preview.prepare(self.folder, dest, "unused")
        self.assertFalse(dest.exists())

    def test_46_candidate_has_its_own_links_and_pins(self):
        tag = "v1.0-beta.4.6-rc2"
        with patch.object(downloads, "verify", return_value=[Path("asset.part1")]) as verify:
            table = downloads.table(self.folder, stage_preview.VERSION, "keyring", preview=True, candidate=tag)
            self.assertEqual(table.count("/" + tag + "/asset.part1"), 3)
            self.assertEqual(verify.call_count, 3)
            for bad in (tag.replace("4.6", "4.5"), "v1.0-beta.4.6-rc0", tag + "/foo"):
                with self.assertRaises(ValueError):
                    downloads.table(self.folder, stage_preview.VERSION, "keyring", preview=True, candidate=bad)
        with self.assertRaisesRegex(ValueError, "separate JSON manifest"):
            stage_preview.prepare(self.folder, self.folder / "result", "unused", manifest=self.folder / "pins.json")

    def test_45_all_editions(self):
        with patch.object(downloads, "verify", return_value=[]) as verify:
            table = downloads.table(self.folder, "1.0-beta.4.5", "keyring", preview=True)
            self.assertEqual(verify.call_count, 3)
            for name in ("Ubuntu LTS", "Arch Lite", "Arch Offline"):
                self.assertIn(name, table)

    def test_numeric_order(self):
        files = [self.part(i) for i in range(1, 13)]
        self.assertEqual(downloads.parts(self.folder, self.name), files)

    def test_preview_parts_cannot_mix_with_public_parts(self):
        preview = self.folder / (self.name + ".preview.part1")
        preview.write_bytes(b"preview")
        self.assertEqual(downloads.parts(self.folder, self.name, preview=True), [preview])
        self.part(1)
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name, preview=True)

    def test_missing_and_empty(self):
        self.part(1)
        self.part(3)
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)
        self.part(2).write_bytes(b"")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)

    def test_signature_and_checksum_are_both_required(self):
        self.part(1)
        path = self.folder / (self.name + ".sha256")
        digest = hashlib.sha256(b"\x01").hexdigest()
        path.write_text(f"{digest}  {self.name}")
        with patch.object(downloads.subprocess, "Popen") as process:
            verifier = process.return_value.__enter__.return_value
            verifier.returncode = 1
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")
            verifier.returncode = 0
            self.assertEqual(len(downloads.verify(self.folder, self.name, "keyring")), 3)
            self.part(2)
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")


class GuestPlanTests(unittest.TestCase):
    def test_guest_scan_accepts_only_the_scratch_disk(self):
        scratch = {"path": "/dev/vda", "parts": [], "size": 40 << 30, "seq": 7}
        cases = [
            ([], "/dev/vda", False),
            ([scratch, {"path": "/dev/zram0"}], "/dev/vda", False),
            ([scratch, {"path": "/dev/sdb"}], "/dev/vda", False),
            ([scratch], "/dev/sda", False),
            ([scratch], "/dev/vda", True),
        ]
        for disks, target, valid in cases:
            plan = json.dumps({"disk": target, "mode": "whole"})
            with (
                self.subTest(disks=disks, target=target),
                patch("sys.argv", ["confirm", "test-backend"]),
                patch("sys.stdin", io.StringIO(plan)),
                patch("sys.stdout", new_callable=io.StringIO) as output,
                patch("sys.stderr", new_callable=io.StringIO),
                patch("subprocess.check_output", return_value=json.dumps(disks)),
            ):
                if valid:
                    exec(qemu_smoke.CONFIRM_TARGET, {})
                    self.assertEqual(json.loads(output.getvalue())["confirmed_devices"], {target: [7, None, 40 << 30]})
                else:
                    with self.assertRaisesRegex(SystemExit, "Unexpected guest disk"):
                        exec(qemu_smoke.CONFIRM_TARGET, {})

    def test_both_live_desktops_start_real_windows(self):
        for base in ("arch", "ubuntu"):
            script = qemu_smoke.live_session(base)
            subprocess.run(["bash", "-n"], input=script, text=True, check=True)
            self.assertIn("set -- " + base, script)
            self.assertIn("window.is_viewable()", script)
            self.assertIn("furros-control-center", script)
            self.assertIn("FURROS_LIVE_UI_OK", script)

    def plan(self, *args, **kwargs):
        script = qemu_smoke.install(*args, **kwargs)
        subprocess.run(["bash", "-n"], input=script, text=True, check=True)
        return json.loads(script.split("<<'PLAN'\n")[1].split("\nPLAN")[0]), script

    def test_only_arch_lite_requests_deferred_downloads(self):
        plan, _ = self.plan(False)
        self.assertIs(plan["allow_deferred_download"], True)
        for kwargs in ({"offline": True}, {"offline": True, "ubuntu": True}):
            plan, _ = self.plan(**kwargs)
            self.assertNotIn("allow_deferred_download", plan)

    def test_arch_first_boot_matches_the_installer_selection(self):
        for name in ("linux", "linux-zen", "linux-lts", "linux-cachyos"):
            with self.subTest(kernel=name):
                plan, _ = self.plan(True, kernel=name)
                self.assertEqual(plan["kernel"], name)
                check = qemu_smoke.boot_check(name)
                subprocess.run(["bash", "-n"], input=check, text=True, check=True)
                self.assertIn(f'pkgbase")" = {name}\n', check)
                self.assertIn("pacman -Q linux linux-zen linux-lts linux-cachyos", check)
        self.assertNotIn("linux-cachyos", qemu_smoke.boot_check("linux", migration=True))
        with self.assertRaises(ValueError):
            qemu_smoke.boot_check("unknown")
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, ubuntu=True, kernel="linux-zen")

    def test_qa_units_fit_firmware_and_run_from_ram(self):
        for key, unit in qemu_smoke.TEST_UNITS:
            data = f"io.systemd.credential:{key}={unit}".encode()
            self.assertLessEqual(len(data), 255)
        self.assertIn("Wants=qa.service", dict(qemu_smoke.TEST_UNITS)["systemd.unit-dropin.multi-user.target"])
        self.assertIn("cat /sys/firmware/qemu_fw_cfg/", qemu_smoke.UNIT)
        self.assertIn("bash /run/qa", qemu_smoke.UNIT)

    def test_fixed_iso_boot(self):
        stage = qemu_smoke.stage_fixed_iso(5772476416)
        subprocess.run(["bash", "-n"], input=stage, text=True, check=True)
        self.assertLess(stage.index("FURROSQA"), stage.index("sgdisk"))
        self.assertLess(stage.index("wipefs -n"), stage.index("sgdisk"))
        self.assertIn("copytoram=y", stage)
        self.assertIn("count=5772476416", stage)
        self.assertIn("img_loop=FurrOS-Beta5/live.iso ", stage)
        self.assertIn("image=/run/qa-data/FurrOS-Beta5/live.iso", stage)
        self.assertIn("cmp -n 5772476416", stage)
        plan, script = self.plan(True, alongside="free", fixed_iso=True)
        self.assertNotIn("shrink", plan)
        self.assertNotIn("mkfs.ntfs", script)
        self.assertNotIn("furros_keep_windows", stage)
        self.assertNotIn("NO_USB_PREFLIGHT_OK", script)
        self.assertNotIn("sgdisk", script)
        self.assertLess(script.index("RAM_BOOT_OK"), script.index("DESKTOP_SOURCE_OK"))
        self.assertLess(script.index("DESKTOP_SOURCE_OK"), script.index("submit_plan"))
        self.assertIn("ESP_MSR_OK", script)
        self.assertIn("NTFS_OK", script)
        self.assertLess(script.index("submit_plan"), script.index("sha256sum -c /run/qa-data/live.sha256"))

    def test_fixed_iso_protected_lab_boot(self):
        stage = qemu_smoke.stage_fixed_iso(5772476416, protected_windows=True)
        subprocess.run(["bash", "-n"], input=stage, text=True, check=True)
        self.assertIn("img_loop=FurrOS/live.iso copytoram=y furros_keep_windows=$uuid", stage)
        self.assertIn("image=/run/qa-data/FurrOS/live.iso", stage)
        self.assertNotIn("FurrOS-Beta5", stage)
        _, script = self.plan(True, alongside="free", fixed_iso=True, protected_windows=True)
        self.assertNotIn("DESKTOP_SOURCE_OK", script)
        self.assertIn("ESP_MSR_OK", script)
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, alongside="free", protected_windows=True)
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, alongside="free", fixed_iso=True, protected_windows=True, ubuntu=True)
        # Only the read-only preflight may name the partitioner, in a plan assertion.
        self.assertEqual([line.strip() for line in script.splitlines() if "sgdisk" in line],
                         ['assert recipe["cmd"][0] == "sgdisk"'])
        self.assertIn("furros_keep_windows=$uuid", stage)
        self.assertLess(script.index("RAM_BOOT_OK"), script.index("NO_USB_PREFLIGHT_OK"))
        self.assertLess(script.index("NO_USB_PREFLIGHT_OK"), script.index("submit_plan"))
        self.assertLess(script.index("submit_plan"), script.index("sha256sum -c /run/qa-data/live.sha256"))
        for other in ({"fixed_iso": True, "ubuntu": True}, {"fixed_iso": False}):
            _, check = self.plan(True, alongside="free", **other)
            self.assertNotIn("live.sha256", check)
        self.assertIn("NTFS_OK", script)
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, alongside="shrink", fixed_iso=True)

    def test_kde_session(self):
        plan, script = self.plan(False, desktop="kde")
        self.assertTrue(plan["autologin"])
        self.assertEqual(plan["desktop"], "kde")
        self.assertNotIn("mkfs.ntfs", script)

    def test_manual_uses_only_existing_root_and_esp(self):
        plan, script = self.plan(True, manual=True, filesystem="btrfs")
        self.assertEqual(plan["mode"], "manual")
        self.assertLess(script.index("FURROSQA"), script.index("sgdisk"))
        self.assertLess(script.index("wipefs -n"), script.index("sgdisk"))
        for check in ["MANUAL_OK", "NTFS_OK", "furros-storage-transaction", "old_layout"]:
            self.assertIn(check, script)
        parts = [{"path": f"/dev/vda{n}", "partuuid": str(n), "size": n << 30} for n in range(1, 5)]
        disk = {"path": "/dev/vda", "seq": "7", "parts": parts}
        with (
            patch("sys.argv", ["confirm", "test-backend"]),
            patch("sys.stdin", io.StringIO(json.dumps(plan))),
            patch("sys.stdout", new_callable=io.StringIO) as output,
            patch("sys.stderr", new_callable=io.StringIO),
            patch("subprocess.check_output", return_value=json.dumps([disk])),
        ):
            exec(qemu_smoke.CONFIRM_TARGET, {})
            self.assertEqual(set(json.loads(output.getvalue())["confirmed_devices"]), {"/dev/vda1", "/dev/vda4"})
        with self.assertRaises(ValueError):
            qemu_smoke.install(True, manual=True, alongside="free")

    def test_alongside(self):
        for mode in ("free", "shrink"):
            plan, script = self.plan(True, alongside=mode)
            self.assertEqual(plan["mode"], "alongside")
            self.assertEqual(plan["esp"], "/dev/vda1")
            self.assertEqual("shrink" in plan, mode == "shrink")
            self.assertLess(script.index("FURROSQA"), script.index("sgdisk"))
            self.assertLess(script.index("wipefs -n"), script.index("sgdisk"))
            self.assertIn('= vda\ntest -z "$(wipefs -n /dev/vda)"', script)
            self.assertGreater(script.index("NTFS_OK"), script.index("furros-installer-backend --install"))
            self.assertNotIn("RELEASE_BYTES", script)
            self.assertNotIn("NTFS_END", script)
