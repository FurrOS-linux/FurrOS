"""Run the shared postflight code against a disposable boot tree."""
from pathlib import Path
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / "src/update-center/update_safety.sh"


class BootTests(unittest.TestCase):
    def check_boot(self, base="arch", failure="", success=False, unchanged=False):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("boot/vmlinuz-linux", "boot/initramfs-linux.img",
                         "boot/vmlinuz-6.1", "boot/initrd.img-6.1",
                         "usr/lib/modules/6.1/vmlinuz", "usr/lib/modules/6.1/build/Makefile"):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"fixture")
            if failure == "headers":
                (root / "usr/lib/modules/6.1/build/Makefile").unlink()
            if failure == "image":
                (root / "boot/vmlinuz-linux").write_bytes(b"old")
            source = SOURCE.read_text().replace("/usr/lib/modules/", tmp + "/usr/lib/modules/")
            source = source.replace("/boot/", tmp + "/boot/")
            fixture = r"""
set -eu -o pipefail
pacman() {
    [[ $1 == -Qq && $failure != pacman_error ]] || return 1
    echo linux
    if [[ $failure == missing_tree ]]; then echo linux-cachyos; fi
}
update_kernel_state() {
    [[ $failure != empty ]] || return 0
    printf '6.1\t%s\tnew\n' "$package_name"
}
update_boot_tools_state() { if [[ $failure == absent ]]; then echo "nvidia-580xx-dkms 570.1-1"; fi; }
update_stage() { echo "$@"; }
update_root() {
    case $1 in
        lsinitcpio|lsinitramfs)
            [[ $failure != initrd ]] || return 1
            if [[ $failure == stale ]]; then echo lib/modules/6.0/kernel/
            else echo usr/lib/modules/6.1/kernel/; fi ;;
        furrboot-update) [[ $failure != loader ]] ;;
        *) return 1 ;;
    esac
}
furrboot-update() { return 1; }
dkms() {
    if [[ $failure == absent ]]; then return 0; fi
    if [[ $failure == built ]]; then echo 'nvidia/570.1, 6.1, x86_64: built'; return; fi
    if [[ $# == 1 || $failure != dkms ]]; then echo 'nvidia/570.1, 6.1, x86_64: installed'; fi
}
modinfo() {
    if [[ $failure == drm && $5 == nvidia_drm ]]; then return 1; fi
    if [[ $failure == uvm && $5 == nvidia_uvm && $4 == vermagic ]]; then echo "6.0 SMP"; return 0; fi
    if [[ $4 == version ]]; then
        if [[ $failure == driver ]]; then echo 560; else echo 570.1; fi
    elif [[ $failure == vermagic ]]; then echo '6.0 SMP'; else echo '6.1 SMP'; fi
}
failure=$2
package_name=linux
if [[ $1 == ubuntu ]]; then package_name=6.1; fi
before=''
if [[ $3 == True ]]; then before=$(update_kernel_state "$1"); fi
update_postflight "$1" "$before" "$(update_boot_tools_state "$1")" || exit 1
"""
            run = subprocess.run(["bash", "-c", source + fixture, "test", base, failure, str(unchanged)],
                                 capture_output=True, text=True, timeout=5)
            self.assertIn("boot-check-start", run.stdout)
            self.assertEqual(run.returncode, 0 if success else 1, run.stderr)
            self.assertEqual(f"boot-check {int(not unchanged)}" in run.stdout, success)

    def test_inventory(self):
        check = SOURCE.read_text() + r"""
set -eu -o pipefail
pacman() { [[ $1 == -Qq ]] || return 1; printf '%s' "$packages"; }
packages=$1
update_arch_kernel_inventory "$2"
"""

        def verify(packages, rows, expected):
            proc = subprocess.run(["bash", "-c", check, "test", "\n".join(packages), "\n".join(rows)],
                                  capture_output=True, text=True, timeout=5)
            self.assertEqual(proc.returncode, expected, proc.stderr)
            return proc.stderr

        kernels = ["linux", "linux-zen", "linux-lts", "linux-cachyos"]
        rows = [f"6.{index}\t{pkg}\t{pkg} 6.1\tstamp" for index, pkg in enumerate(kernels)]
        verify(kernels, rows, 0)
        verify(["linux", "linux-cachyos-headers", "linux-zen-tools"], rows[:1], 0)
        verify(["custom"], ["6.1\tcustom\tcustom 6.1"], 0)
        verify([], rows, 1)
        for i, pkg in enumerate(kernels):
            with self.subTest(pkg=pkg):
                self.assertIn(f"pacman -Qk {pkg}.", verify(kernels, rows[:i] + rows[i + 1:], 1))
                self.assertIn("found 2", verify(kernels, rows + [rows[i]], 1))

    def test_missing_tree_alongside_a_working_kernel(self):
        self.check_boot(failure="missing_tree")
        self.check_boot(failure="missing_tree", unchanged=True)
        self.check_boot(failure="pacman_error")
        self.check_boot(base="ubuntu", failure="pacman_error", success=True)

    def test_complete_boot_files(self):
        for base in ("arch", "ubuntu"):
            with self.subTest(base=base):
                self.check_boot(base, success=True)

    def test_partial_transaction_is_not_success(self):
        for base in ("arch", "ubuntu"):
            for failure in ("empty", "headers", "initrd", "stale", "built", "dkms", "vermagic", "driver", "drm", "uvm", "loader"):
                with self.subTest(base=base, failure=failure):
                    self.check_boot(base, failure)
        self.check_boot(failure="image")

    def test_check_even_when_kernel_version_and_timestamps_did_not_change(self):
        for failure in ("initrd", "stale", "loader", "dkms", "absent", "headers"):
            with self.subTest(failure=failure):
                self.check_boot(failure=failure, unchanged=True)
        self.check_boot(success=True, unchanged=True)
