"""Exercise the pacman pre-transaction hook against a private, simulated target."""
import os
import socket
from pathlib import Path
import subprocess
import tempfile
import unittest


HOOK = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/lib/furros/snapshot-before-upgrade"


@unittest.skipUnless(os.name == "posix", "uses bash and POSIX filesystem semantics")
class SnapshotHook(unittest.TestCase):
    def invoke(self, *, fs="btrfs", bad="", number="7", link=False, bus=False, chroot=False, failure=False):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "config").write_text('SUBVOLUME="/"\n')
            (root / "record").mkdir()
            (root / ".snapshots/7/snapshot").mkdir(parents=True)
            if link:
                (root / ".snapshots").rename(root / "tree")
                (root / ".snapshots").symlink_to(root / "tree")
            if bus:
                with socket.socket(socket.AF_UNIX) as sock:
                    sock.bind(tmp + "/bus")
            for name, stub in (
                ("virt", "exit 0" if chroot else "exit 1"),
                ("findmnt", 'echo "$FS"'),
                ("btrfs", '[ "$1 $2" = "subvolume show" ] || exit 99\ntest "$3" != "$BAD"'),
                ("snapper", 'echo "$*" >>"$WORK/called"\n[ "$FAIL" != yes ] || exit 3\necho "$NUMBER"'),
            ):
                p = root / name
                p.write_text("#!/bin/sh\n" + stub + "\n")
                p.chmod(0o755)
            script = HOOK.read_text().replace("/run/archiso", tmp + "/live")
            script = script.replace("/etc/snapper/configs/root", tmp + "/config")
            script = script.replace("/usr/bin/snapper", tmp + "/snapper").replace("/usr/bin/btrfs", tmp + "/btrfs")
            script = script.replace("/run/furros-update", tmp + "/record").replace("/.snapshots", tmp + "/.snapshots")
            script = script.replace("/run/dbus/system_bus_socket", tmp + "/bus")
            script = script.replace("/usr/bin/systemd-detect-virt", tmp + "/virt")
            env = dict(FAIL="yes" if failure else "no", PATH=f"{tmp}:/usr/bin:/bin", FS=fs, NUMBER=number, WORK=tmp,
                       BAD=tmp + bad if bad.startswith("/.snapshots") else bad)
            proc = subprocess.run(["bash", "-c", script], env=env, text=True, capture_output=True)
            self.calls = (root / "called").read_text().splitlines() if (root / "called").exists() else []
            record = root / "record/snapshot"
            return proc, (root / "called").exists(), record.read_text().strip() if record.exists() else None

    def test_keep_daemon_in_sync_but_do_not_contact_live_bus_from_chroot(self):
        for bus, chroot, direct in ((True, False, False), (True, True, True), (False, False, True)):
            with self.subTest(bus=bus, chroot=chroot):
                proc, _, _ = self.invoke(bus=bus, chroot=chroot)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertEqual(len(self.calls), 1)
                self.assertEqual("--no-dbus" in self.calls[0].split(), direct)

    def test_no_blind_retry_after_creation_failed(self):
        proc, called, number = self.invoke(bus=True, failure=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertTrue(called)
        self.assertEqual(len(self.calls), 1)
        self.assertIsNone(number)

    def test_bad_root_or_snapshot_store_stops_before_creation(self):
        for args in ({"bad": "/"}, {"bad": "/.snapshots"}, {"link": True}):
            proc, called, number = self.invoke(**args)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("cannot verify Btrfs subvolume", proc.stderr)
            self.assertFalse(called)
            self.assertIsNone(number)

    def test_a_directory_alone_is_not_a_rollback_point(self):
        for args in ({"bad": "/.snapshots/7/snapshot"}, {"number": "0"}, {"number": "../7"}):
            proc, called, number = self.invoke(**args)
            self.assertNotEqual(proc.returncode, 0)
            self.assertTrue(called)
            self.assertIsNone(number)

    def test_actual_subvolume_only(self):
        proc, called, number = self.invoke()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertTrue(called)
        self.assertEqual(number, "7")

    def test_ext4_does_not_attempt_snapshots(self):
        proc, called, number = self.invoke(fs="ext4")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertFalse(called)
        self.assertEqual(number, "unavailable")


@unittest.skipUnless(os.name == "posix", "uses bash")
class BootMenu(unittest.TestCase):
    def simulate(self, result):
        script = (HOOK.parents[5] / "bootloader/furros/furrboot-update").read_text()
        part = script.split("# ---------- snapshots ----------", 1)[1]
        part = part.split("# ---------- clean up", 1)[0]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for i in ("1", "2"):
                boot = root / i / "snapshot/boot"
                boot.mkdir(parents=True)
                (boot / "vmlinuz-linux").touch()
                (boot / "initramfs-linux.img").touch()
            # Simulate a daemon that has only seen snapshot 1 and a newer disk list.
            fixtures = r"""
set -euo pipefail
MAIN=linux DIRECT=1 PARTUUID=TEST T_SNAP=Snapshot T_MANUAL=manual
KEEP_SNAPSHOTS=12
log(){ echo "$*"; }
snapper(){
    if [[ $* == *get-config* ]]; then return 0; fi
    if [[ $RESULT == empty ]]; then return 0; fi
    echo '1||2000-01-01 01:00|number||first'
    if [[ $RESULT == partial ]]; then return 1; fi
    if [[ $1 == --no-dbus ]]; then echo '2||2000-01-02 02:00|number||second'; fi
}
initrd_name(){ echo initramfs-linux.img; }
btrfs(){ echo "/@snapshots/$num/snapshot"; }
ascii(){ echo "$1"; }
cmdline_for(){ echo "rootflags=subvol=$1"; }
lim_entry(){ :; }
write_entry(){ echo "$*"; }
"""
            return subprocess.run(
                ["bash", "-c", fixtures + part], text=True, capture_output=True,
                env=dict(PATH="/usr/bin:/bin", SNAPDIR=tmp, RESULT=result),
            )

    def test_reads_fresh_snapshot_and_keeps_the_older_one(self):
        proc = self.simulate("ok")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        lines = proc.stdout.splitlines()
        self.assertEqual([line.split()[0] for line in lines], ["snapshot-2", "snapshot-1"])
        for line in lines:
            self.assertIn("systemd.volatile=overlay", line)
            self.assertIn("systemd.mask=systemd-remount-fs.service", line)

    def test_incomplete_listing_aborts_before_pruning(self):
        for result in ("partial", "empty"):
            with self.subTest(result=result):
                proc = self.simulate(result)
                self.assertNotEqual(proc.returncode, 0)
                self.assertIn("keeping existing recovery entries", proc.stderr)
                self.assertNotIn("snapshot-", proc.stdout)
