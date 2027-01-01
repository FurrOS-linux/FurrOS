"""Verify the Ubuntu wrapper's final status independently of APT and the host."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


CLI = Path(__file__).resolve().parents[1] / "ubuntu/overlay/usr/local/bin/furros-update"
STUBS = """
update_start() { update_channel_fd=0; }
update_stage() { echo "stage $*"; }
update_space() { :; }
update_kernel_state() { echo linux; }
update_boot_tools_state() { echo grub; }
update_snapshot() { :; }
update_postflight() { :; }
findmnt() { echo /; }
find() { :; }
sleep() { :; }
sudo() {
    case "$1" in
        dpkg) return 0 ;;
        "$release_channel")
            [[ "$2 $3" == 'ubuntu apply' ]] || return 90
            return "$CHANNEL_RESULT" ;;
        apt-get)
            if [[ " $* " == *' --no-download full-upgrade '* ]]; then
                echo apt-transaction
                return "$APT_RESULT"
            fi
            return 0 ;;
        *) return 91 ;;
    esac
}
"""


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "requires Bash")
class UbuntuChannelStatus(unittest.TestCase):
    def run_wrapper(self, channel, apt=0):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "sed").symlink_to(shutil.which("sed"))
            (root / "helpers").write_text(STUBS)
            (root / "channel").touch(mode=0o700)
            source = CLI.read_text()
            source = source.replace("/usr/lib/furros/update-center/update_safety.sh", "./helpers")
            source = source.replace("/usr/lib/furros/update-center/release_channel", "./channel")
            for path in ("/usr/share/furros", "/usr/lib/furros", "/usr/local/bin", "/etc/", "/var/run/"):
                source = source.replace(path, "." + path)
            # Only sed is in PATH. Neither the system package manager nor sudo is accessible.
            return subprocess.run(
                [shutil.which("bash"), "-c", source], cwd=root,
                env={"PATH": tmp, "HOME": tmp, "LANG": "en", "CHANNEL_RESULT": str(channel),
                     "APT_RESULT": str(apt)}, capture_output=True, text=True, timeout=5,
            )

    def test_partial_success_reports_channel_code(self):
        result = self.run_wrapper(7)
        self.assertIn("stage channel 7", result.stdout)
        self.assertIn("apt-transaction", result.stdout)
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertIn("channel activation failed", result.stderr)
        self.assertNotIn("Done!", result.stdout)

    def test_success_and_unchanged_channel(self):
        for status in (0, 4):
            with self.subTest(status=status):
                result = self.run_wrapper(status)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("Done!", result.stdout)

    def test_channel_conflict_skips_apt(self):
        result = self.run_wrapper(6)
        self.assertEqual(result.returncode, 6, result.stderr)
        self.assertNotIn("stage dpkg", result.stdout)
        self.assertNotIn("apt-transaction", result.stdout)

    def test_interruption_skips_apt(self):
        result = self.run_wrapper(130)
        self.assertEqual(result.returncode, 130, result.stderr)
        self.assertNotIn("apt-transaction", result.stdout)

    def test_apt_failure_has_priority(self):
        result = self.run_wrapper(7, 100)
        self.assertEqual(result.returncode, 100, result.stderr)
        self.assertNotIn("Done!", result.stdout)
