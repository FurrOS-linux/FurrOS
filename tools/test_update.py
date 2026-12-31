"""Exercise the CLI against isolated keyring and command fixtures."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


UPDATE = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin/furros-update"
SAFETY_SOURCE = "source /usr/lib/furros/update-center/update_safety.sh"
SIGNATURES = "PackageRequired\nPackageTrustedOnly\nDatabaseRequired\nDatabaseTrustedOnly"
REVOKED = "6D7CF8FE1B59637ACAA90BF66FA5E284DD02E46E"
CURRENT = "1234567890ABCDEF1234567890ABCDEF12345678"
STUBS = r"""
gettext() { printf '%s' "${!#}"; }
gpg() {
    [[ $* == *"--show-keys -- keyring"* ]] || return 1
    printf 'pub:-:\nfpr:::::::::%s:\n' "$ACTUAL_KEY"
}
update_start() { update_channel_fd=0; [[ ${BUSY:-0} == 0 ]]; }
update_stage() { :; }
update_space() { :; }
update_root() { "$@"; }
update_lock=fixture-lock
update_kernel_state() { printf '%s' fixture; }
update_boot_tools_state() { :; }
update_postflight() { [[ ${BOOT_OK:-1} == 1 ]]; }
pacman-conf() {
    if (( REPO_RESULT )); then return "$REPO_RESULT"; fi
    case "$*" in
        --repo-list) printf '%s\n' "$REPOS" ;;
        '--repo furros SigLevel') printf '%s' "$REPO_SIGLEVEL" ;;
        SigLevel) printf '%s' "$SIGLEVEL" ;;
        *) return 99 ;;
    esac
}
checkupdates() { printf '%s' "$PACKAGES"; return "$RESULT"; }
notify-send() { echo notified; }
sudo() {
    if [[ $* == '/usr/local/bin/furros-update --repair-arch-mirrors' ]]; then
        UID_FIXTURE=0 repair_arch_mirrors
    else
        "$@"
    fi
}
id() { echo "$UID_FIXTURE"; }
pacman() {
    case "$1" in
        -Syu)
            echo "transaction $*"
            if [[ -f arch-mirrorlist ]]; then cat arch-mirrorlist; fi
            if [[ -n "$PACMAN_ERROR" ]]; then printf '%s\n' "$PACMAN_ERROR" >&2; fi
            return "$PACMAN_RESULT" ;;
        -Qq) [[ $INSTALLED == *" $2 "* ]] ;;
        *) return 99 ;;
    esac
}
furros-desktop() { printf '%s\n' "$DESKTOP"; }
stat() {
    [[ $2 == */. && ${AUTOFS:-} != failed ]] || return 1
    touch entered
}
findmnt() {
    [[ -n "$FSTAB_FIXTURE" ]] || return 1
    case "$*" in
        *" TARGET") printf '%s\n' "$FSTAB_FIXTURE" ;;
        *"--fstab"*) printf '%s\n' /dev/test1 ;;
        *)
            if [[ -n ${AUTOFS:-} ]]; then
                [[ " $* " == *" -t noautofs "* ]] || echo systemd-1
                [[ -e entered && $AUTOFS != empty ]] || return 1
            fi
            printf '%s %s\n' "${DEVICE:-/dev/test1}" "${FSTYPE:-vfat}" ;;
    esac
}
mountpoint() { [[ $MOUNTS == *" $2 "* ]]; }
mount() {
    [[ ${MOUNT_OK:-0} == 1 && $1 == -- ]] || return 1
    MOUNTS+=" $2 "
    echo "mounted $2"
}
yay() { echo aur; return "$AUR_RESULT"; }
flatpak() { echo "flatpak $*"; return "$FLATPAK_RESULT"; }
pacdiff() {
    if [[ -n "$PACNEW" ]]; then printf '%s\n' "$PACNEW"; fi
    return "$PACDIFF_RESULT"
}
"""


class UpdateTests(unittest.TestCase):
    def invoke(self, option=None, *, trusted=None, revoked=REVOKED, live=False, mirrorlist=None, **env):
        script = UPDATE.read_text(encoding="utf-8")
        for absolute, fixture in {
            SAFETY_SOURCE: ":",
            '"$guard" --hook-dirs': 'echo --hookdir=/test/hooks; exit "$GUARD_STATUS"',
            "exec /usr/lib/furros/update-center/update_keys":
                'echo checked-keyring; exit "$KEY_CHECK_RESULT"',
            "/usr/lib/furros/update-center/update_sources": "./fixture-update-sources",
            "/usr/share/pacman/keyrings/furros.gpg": "keyring",
            "/usr/share/pacman/keyrings/furros-trusted": "trusted",
            "/usr/share/furros/revoked-signers": "revoked",
            "/run/archiso": "archiso",
            "/proc/cmdline": "cmdline",
            "/etc/pacman.d/mirrorlist": "arch-mirrorlist",
            "/etc/pacman.conf": "fixture-pacman.conf",
        }.items():
            script = script.replace(absolute, fixture)
        settings = dict(
            ACTUAL_KEY=CURRENT, REPOS="core\nextra", REPO_RESULT="0", REPO_SIGLEVEL=SIGNATURES,
            SIGLEVEL=SIGNATURES, RESULT="0", PACKAGES="", UID_FIXTURE="1000",
            GUARD_STATUS="0", INSTALLED="", DESKTOP="", FSTAB_FIXTURE="/", MOUNTS="", PACMAN_ERROR="",
            PACMAN_RESULT="0", AUR_RESULT="0", FLATPAK_RESULT="0",
            PACDIFF_RESULT="0", PACNEW="", XDG_SESSION_TYPE="", FURROS_KEEP_UPDATE_CHANNEL="1",
        )
        settings.update({key: str(value) for key, value in env.items()})
        with tempfile.TemporaryDirectory() as location:
            fixture = Path(location)
            (fixture / "keyring").write_bytes(b"fixture")
            (fixture / "cmdline").write_text(env.get("BOOT_ARGS", ""))
            if live:
                (fixture / "archiso").mkdir()
            if trusted is not None:
                (fixture / "trusted").write_bytes(trusted.encode())
            if revoked is not None:
                (fixture / "revoked").write_bytes((revoked + "\n").encode())
            if mirrorlist is not None:
                (fixture / "arch-mirrorlist").write_text(mirrorlist, encoding="utf-8", newline="\n")
            return subprocess.run(
                ["bash", "--noprofile", "--norc", "-s", "--", *([] if option is None else [option])],
                text=True, encoding="utf-8", capture_output=True, timeout=10,
                input=STUBS + script, cwd=location, env={**os.environ, **settings},
            )

    def test_direct_geo_sources_are_repaired_only_in_stock_arch_sections(self):
        geo = "Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n"
        custom = "Server = https://example.org/$repo/os/$arch\n"
        raw = "[core]\n"+geo+"[extra]\n"+geo+custom+"[furros]\n"+geo
        with tempfile.TemporaryDirectory() as tmp:
            conf = Path(tmp)/"pacman.conf"
            conf.write_text(raw)
            functions = UPDATE.read_text().replace(SAFETY_SOURCE, ":").split("case ${1:-} in")[0]
            call = '/usr/lib/furros/update-center/repair_mirrors "$1" < "$arch_config"'
            self.assertIn(call, functions)
            # Baseline for the portable 4.7 launcher. Rust compares the same
            # fixtures with its built helper in the update-center suite.
            legacy = Path(__file__).with_name("migration") / "legacy-mirrors.sh"
            functions = functions.replace(call, legacy.read_text(encoding="utf-8"))
            script = functions + '\narch_config="$1"\narch_config_with_fallbacks print'
            for _ in range(2):
                out = subprocess.check_output(["bash", "-c", script, "bash", str(conf)], text=True)
                self.assertEqual(out.count("fastly.mirror"), 1)
                self.assertEqual(out.count("mirrors.edge"), 1)
                self.assertTrue(out.endswith("[extra]\n"+geo+custom+"[furros]\n"+geo))
                self.assertEqual(conf.read_text(),raw)
                raw = out
                conf.write_text(raw)

    def test_legacy_nvidia_adds_only_managed_hooks(self):
        run = self.invoke(INSTALLED=" nvidia-580xx-utils ")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("transaction -Syu --hookdir=/test/hooks", run.stdout)
        self.assertNotIn("--hookdir", self.invoke(INSTALLED=" nvidia-utils ").stdout)
        run = self.invoke(INSTALLED=" nvidia-580xx-utils ", GUARD_STATUS="1")
        self.assertNotEqual(run.returncode, 0)
        self.assertNotIn("transaction", run.stdout)

    def test_numeric_output(self):
        for result, packages, count in [(2, "", "0"), (0, "a 1 -> 2\nb 2 -> 3\n", "2")]:
            run = self.invoke("--check", RESULT=result, PACKAGES=packages)
            self.assertEqual((run.returncode, run.stdout.strip(), run.stderr), (0, count, ""))

    def test_failure_is_not_zero_updates(self):
        run = self.invoke("--check", RESULT=1)
        self.assertEqual((run.returncode, run.stdout), (1, ""))
        self.assertIn("pacman", run.stderr)

    def test_migration_advice(self):
        for option in ("--check", "--notify", "--verify-keys", None):
            for trusted in (None, "", REVOKED.lower() + ":4:\n"):
                with self.subTest(option=option, trusted=trusted):
                    run = self.invoke(option, REPOS="core\nfurros", trusted=trusted)
                    self.assertEqual((run.returncode, run.stdout), (1, ""))
                    self.assertIn("Migrate", run.stderr)

    def test_mismatched_key_and_corrupt_revocation_list(self):
        for extras in (dict(ACTUAL_KEY=REVOKED), dict(revoked=None), dict(revoked="short"),
                       dict(revoked="x" * 40), dict(ACTUAL_KEY="")):
            with self.subTest(extra=extras):
                run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n", **extras)
                self.assertEqual((run.returncode, run.stdout), (1, ""))
        run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n", revoked="")
        self.assertEqual((run.returncode, run.stdout), (0, "0\n"))

    def test_blank_lines_in_revocation_list_do_not_match_current_key(self):
        run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n",
                          revoked=REVOKED + "\n")
        self.assertEqual((run.returncode, run.stdout.strip()), (0, "0"))

    def test_cannot_read_pacman_configuration(self):
        run = self.invoke(REPO_RESULT=7)
        self.assertEqual((run.returncode, run.stdout), (1, ""))
        self.assertIn("Could not read the pacman configuration.", run.stderr)

    def test_verify_keys_preserves_check_status_and_never_updates(self):
        for result in (0, 1):
            run = self.invoke("--verify-keys", REPOS="core\nfurros", trusted=CURRENT + ":4:\n",
                              KEY_CHECK_RESULT=result)
            self.assertEqual((run.returncode, run.stdout), (result, "checked-keyring\n"), run.stderr)
        run = self.invoke("--verify-keys", REPOS="core\nfurros", trusted=CURRENT + ":4:\n",
                          REPO_SIGLEVEL="PackageOptional", KEY_CHECK_RESULT=0)
        self.assertEqual(run.returncode, 1)
        self.assertNotIn("checked-keyring", run.stdout)

    def test_signature_policy_for_furros_repository(self):
        for invalid in ("DatabaseOptional", "DatabaseNever", "PackageOptional", "PackageNever",
                        "DatabaseTrustAll", "PackageTrustAll"):
            with self.subTest(policy=invalid):
                prefix = "Database" if invalid.startswith("Database") else "Package"
                policy = SIGNATURES.replace(prefix + ("TrustedOnly" if invalid.endswith("TrustAll") else "Required"), invalid)
                run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n",
                                  REPO_SIGLEVEL=policy)
                self.assertEqual((run.returncode, run.stdout), (1, ""))
                self.assertIn("requires trusted signatures", run.stderr)
        run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n", REPO_SIGLEVEL="")
        self.assertEqual((run.returncode, run.stdout), (0, "0\n"))

    def test_timer(self):
        self.assertEqual(self.invoke("--notify", RESULT=2).stdout, "")
        self.assertEqual(self.invoke("--notify", PACKAGES="a 1 -> 2").stdout, "notified\n")

    def test_transaction_failure_stops_optional_updates_and_preserves_exit_code(self):
        for error in ("database is locked", "not enough free disk space", "invalid signature", "mirror timed out"):
            with self.subTest(error=error):
                run = self.invoke(PACMAN_RESULT=37, PACMAN_ERROR=error, FLATPAK_RESULT=4, PACNEW="/etc/test.pacnew")
                self.assertEqual(run.returncode, 37)
                self.assertIn("transaction", run.stdout)
                self.assertIn(error, run.stderr)
                self.assertIn("System update failed", run.stderr)
                self.assertNotIn("aur\n", run.stdout)
                self.assertNotIn("flatpak update\n", run.stdout)
                self.assertNotIn("/etc/test.pacnew", run.stdout)
                self.assertNotIn("finished", run.stdout)

    def test_failed_boot_check_stops_optional_updates(self):
        run = self.invoke(BOOT_OK=0)
        self.assertEqual(run.returncode, 1)
        self.assertIn("Boot verification failed", run.stderr)
        self.assertNotIn("flatpak update", run.stdout)
        self.assertNotIn("Update finished", run.stdout)

    def test_unavailable_lock_stops_before_pacman(self):
        run = self.invoke(BUSY=1)
        self.assertEqual(run.returncode, 1)
        self.assertNotIn("transaction", run.stdout)

    def test_system_interrupt_stops_independent_steps(self):
        run = self.invoke(PACMAN_RESULT=130, PACNEW="/etc/test.pacnew")
        self.assertEqual(run.returncode, 130)
        self.assertNotIn("flatpak update", run.stdout)
        self.assertNotIn("/etc/test.pacnew", run.stdout)

    def test_legacy_arch_mirror_gets_two_fallbacks_before_pacman(self):
        geo = "Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n"
        fastly = "Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n"
        edge = "Server = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n"
        for uid in (0, 1000):
            with self.subTest(uid=uid):
                run = self.invoke(UID_FIXTURE=uid, mirrorlist="# Arch Linux\n" + geo)
                self.assertEqual(run.returncode, 0)
                entries = [line for line in run.stdout.splitlines(keepends=True) if line.startswith("Server")]
                self.assertEqual(entries, [fastly, geo, edge])
        custom = "Server = https://archive.archlinux.org/repos/2026/12/01/$repo/os/$arch\n"
        for original in (custom, geo + custom, fastly + geo + edge):
            with self.subTest(original=original):
                run = self.invoke(UID_FIXTURE=0, mirrorlist=original)
                self.assertEqual(run.returncode, 0)
                entries = [line for line in run.stdout.splitlines(keepends=True) if line.startswith("Server")]
                self.assertEqual(entries, original.splitlines(keepends=True))

    def test_branding_without_furros_repository_reports_limited_update(self):
        run = self.invoke(INSTALLED=" furros-branding ")
        self.assertEqual(run.returncode, 0)
        self.assertIn("No FurrOS repository is configured", run.stderr)
        self.assertIn("transaction -Syu\n", run.stdout)

    def test_attached_boot_partitions_and_ext4_default(self):
        run = self.invoke(FSTAB_FIXTURE="/\n/boot\n/boot/efi", MOUNTS=" /boot /boot/efi ")
        self.assertEqual(run.returncode, 0)
        self.assertIn("Update finished", run.stdout)
        run = self.invoke(FSTAB_FIXTURE="/\n/home")
        self.assertEqual(run.returncode, 0)
        self.assertIn("transaction -Syu", run.stdout)

    def test_automount_only_accepts_one_matching_real_device(self):
        for state, device, success in [
            ("active", "/dev/test1", True), ("failed", "/dev/test1", False),
            ("empty", "/dev/test1", False), ("active", "/dev/test2", False),
            ("active", "/dev/test1\n/dev/test2", False),
        ]:
            with self.subTest(state=state, device=device):
                run = self.invoke(FSTAB_FIXTURE="/\n/boot/efi", MOUNTS=" /boot/efi ",
                                  AUTOFS=state, DEVICE=device)
                self.assertEqual(run.returncode, 0 if success else 1, run.stderr)
                self.assertEqual("transaction -Syu" in run.stdout, success)

    def test_efi_requires_fat_filesystem_even_on_the_expected_device(self):
        run = self.invoke(FSTAB_FIXTURE="/\n/boot/efi", MOUNTS=" /boot/efi ", FSTYPE="ext4")
        self.assertEqual(run.returncode, 1)
        self.assertNotIn("transaction", run.stdout)

    def test_unmounted_boot_partition_stops_before_pacman(self):
        for boot in ("/boot", "/boot/efi", "/efi"):
            with self.subTest(boot=boot):
                run = self.invoke(FSTAB_FIXTURE=f"/\n{boot}")
                self.assertEqual(run.returncode, 1)
                self.assertIn("Could not mount the boot filesystem from fstab", run.stderr)
                self.assertIn(f"\n{boot}\n", run.stderr)
                self.assertNotIn("transaction", run.stdout)

    def test_mounts_boot_before_transaction(self):
        run = self.invoke(FSTAB_FIXTURE="/\n/boot\n/boot/efi", MOUNT_OK=1)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertLess(run.stdout.index("mounted /boot\n"), run.stdout.index("mounted /boot/efi\n"))
        self.assertLess(run.stdout.index("mounted /boot/efi\n"), run.stdout.index("transaction"))

    def test_snapshot_rejects_changes_but_allows_inspection(self):
        boot = "root=private\t systemd.volatile=overlay quiet"
        for option in (None, "--center-full-v2", "--center-system", "--repair-arch-mirrors",
                       "--schedule=off", "--acknowledge-interrupted"):
            with self.subTest(option=option):
                run = self.invoke(option, BOOT_ARGS=boot)
                self.assertEqual(run.returncode, 1)
                self.assertIn("Temporary snapshot", run.stderr)
                self.assertNotIn("private", run.stderr)
                self.assertNotIn("transaction", run.stdout)
        self.assertEqual(self.invoke("--check", BOOT_ARGS=boot).returncode, 0)
        self.assertEqual(self.invoke(BOOT_ARGS="other=systemd.volatile=overlay").returncode, 0)

    def test_live_system_rejects_full_update(self):
        run = self.invoke(live=True)
        self.assertEqual(run.returncode, 1)
        self.assertIn("installed system", run.stderr)
        self.assertNotIn("transaction", run.stdout)

    def test_wrong_boot_device_or_unreadable_fstab(self):
        for config in (dict(FSTAB_FIXTURE=""),
                       dict(FSTAB_FIXTURE="/\n/boot/efi", MOUNTS=" /boot/efi ", DEVICE="/dev/test2"),
                       dict(FSTAB_FIXTURE="/\n/boot", MOUNTS=" /boot ", DEVICE="/dev/test1\n/dev/test2")):
            with self.subTest(config=config):
                run = self.invoke(**config)
                self.assertEqual(run.returncode, 1)
                self.assertIn("fstab", run.stderr)
                self.assertNotIn("transaction", run.stdout)

    def test_optional_failures_leave_pacnew_diagnostics_visible(self):
        run = self.invoke(AUR_RESULT=3, FLATPAK_RESULT=4, PACNEW="/etc/pacman.conf.pacnew")
        self.assertEqual(run.returncode, 3)
        self.assertIn("flatpak update", run.stdout)
        self.assertIn("/etc/pacman.conf.pacnew", run.stdout)
        self.assertIn("AUR update failed", run.stderr)
        self.assertIn("Flatpak update failed", run.stderr)
        self.assertNotIn("Update finished.", run.stdout)

    def test_interrupt_stops_optional_sources(self):
        run = self.invoke(AUR_RESULT=130)
        self.assertEqual(run.returncode, 130)
        self.assertNotIn("flatpak update", run.stdout)

    def test_pacdiff_failure_has_specific_message(self):
        run = self.invoke(PACDIFF_RESULT=5)
        self.assertEqual(run.returncode, 5)
        self.assertIn("Could not check for new configuration files.", run.stderr)

    def test_root_only_updates_system_installations(self):
        run = self.invoke(UID_FIXTURE=0)
        self.assertEqual(run.returncode, 0)
        self.assertIn("transaction -Syu", run.stdout)
        self.assertNotIn("aur\n", run.stdout)
        self.assertIn("flatpak update --system", run.stdout)
        self.assertIn("AUR updates require an ordinary user", run.stdout)

    def test_wallpaper_dependencies_share_the_system_transaction(self):
        args = dict(REPOS="extra\nfurros", trusted=CURRENT + ":4:\n", DESKTOP="i3")
        run = self.invoke(**args, INSTALLED=" furros-wallpapers mpv ")
        self.assertEqual(run.returncode, 0)
        self.assertIn("transaction -Syu --asdeps furros/xwinwrap-git\n", run.stdout)
        run = self.invoke(**args, INSTALLED=" furros-wallpapers ", XDG_SESSION_TYPE="wayland")
        self.assertEqual(run.returncode, 0)
        self.assertIn("transaction -Syu\n", run.stdout)

    def test_cinnamon_player_is_wayland_only(self):
        args = dict(REPOS="extra\nfurros", trusted=CURRENT + ":4:\n", DESKTOP="x-cinnamon",
                    INSTALLED=" furros-wallpapers ")
        self.assertIn("furros/mpvpaper", self.invoke(**args, XDG_SESSION_TYPE="wayland").stdout)
        self.assertNotIn("furros/mpvpaper", self.invoke(**args, XDG_SESSION_TYPE="x11").stdout)

    def test_help(self):
        self.assertIn("pacman", self.invoke("--help").stdout)
