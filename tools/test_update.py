"""Exercise the CLI against isolated keyring and command fixtures."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


UPDATE = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin/furros-update"
SIGNATURES = "PackageRequired\nPackageTrustedOnly\nDatabaseRequired\nDatabaseTrustedOnly"
REVOKED = "6D7CF8FE1B59637ACAA90BF66FA5E284DD02E46E"
CURRENT = "1234567890ABCDEF1234567890ABCDEF12345678"
STUBS = r"""
gettext() { printf '%s' "${!#}"; }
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
sudo() { "$@"; }
id() { echo "$UID_FIXTURE"; }
pacman() {
    case "$1" in
        -Syu)
            echo "transaction $*"
            if [[ -n "$PACMAN_ERROR" ]]; then printf '%s\n' "$PACMAN_ERROR" >&2; fi
            return "$PACMAN_RESULT" ;;
        -Qq) [[ $INSTALLED == *" $2 "* ]] ;;
        *) return 99 ;;
    esac
}
furros-desktop() { printf '%s\n' "$DESKTOP"; }
findmnt() {
    [[ -n "$FSTAB_FIXTURE" ]] || return 1
    case "$*" in
        *" TARGET") printf '%s\n' "$FSTAB_FIXTURE" ;;
        *"--fstab"*) printf '%s\n' /dev/test1 ;;
        *) printf '%s\n' "${DEVICE:-/dev/test1}" ;;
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
    def invoke(self, option=None, *, trusted=None, revoked=REVOKED, live=False, **env):
        script = UPDATE.read_text(encoding="utf-8")
        for absolute, fixture in {
            "/usr/share/pacman/keyrings/furros-trusted": "trusted",
            "/usr/share/furros/revoked-signers": "revoked",
            "/run/archiso": "archiso",
        }.items():
            script = script.replace(absolute, fixture)
        settings = dict(
            REPOS="core\nextra", REPO_RESULT="0", REPO_SIGLEVEL=SIGNATURES,
            SIGLEVEL=SIGNATURES, RESULT="0", PACKAGES="", UID_FIXTURE="1000",
            INSTALLED="", DESKTOP="", FSTAB_FIXTURE="/", MOUNTS="", PACMAN_ERROR="",
            PACMAN_RESULT="0", AUR_RESULT="0", FLATPAK_RESULT="0",
            PACDIFF_RESULT="0", PACNEW="", XDG_SESSION_TYPE="",
        )
        settings.update({key: str(value) for key, value in env.items()})
        with tempfile.TemporaryDirectory() as location:
            fixture = Path(location)
            if live:
                (fixture / "archiso").mkdir()
            if trusted is not None:
                (fixture / "trusted").write_bytes(trusted.encode())
            if revoked is not None:
                (fixture / "revoked").write_bytes((revoked + "\n").encode())
            return subprocess.run(
                ["bash", "--noprofile", "--norc", "-s", "--", *([] if option is None else [option])],
                text=True, encoding="utf-8", capture_output=True, timeout=10,
                input=STUBS + script, cwd=location, env={**os.environ, **settings},
            )

    def test_numeric_output(self):
        for result, packages, count in [(2, "", "0"), (0, "a 1 -> 2\nb 2 -> 3\n", "2")]:
            run = self.invoke("--check", RESULT=result, PACKAGES=packages)
            self.assertEqual((run.returncode, run.stdout.strip(), run.stderr), (0, count, ""))

    def test_failure_is_not_zero_updates(self):
        run = self.invoke("--check", RESULT=1)
        self.assertEqual((run.returncode, run.stdout), (1, ""))
        self.assertIn("pacman", run.stderr)

    def test_migration_advice(self):
        for option in ("--check", "--notify", None):
            for trusted in (None, "", REVOKED.lower() + ":4:\n"):
                with self.subTest(option=option, trusted=trusted):
                    run = self.invoke(option, REPOS="core\nfurros", trusted=trusted)
                    self.assertEqual((run.returncode, run.stdout), (1, ""))
                    self.assertIn("Migrate", run.stderr)

    def test_blank_lines_in_revocation_list_do_not_match_current_key(self):
        run = self.invoke("--check", REPOS="core\nfurros", trusted=CURRENT + ":4:\n",
                          revoked=REVOKED + "\n")
        self.assertEqual((run.returncode, run.stdout.strip()), (0, "0"))

    def test_cannot_read_pacman_configuration(self):
        run = self.invoke(REPO_RESULT=7)
        self.assertEqual((run.returncode, run.stdout), (1, ""))
        self.assertIn("Could not read the pacman configuration.", run.stderr)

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

    def test_transaction_failure_stops_other_sources(self):
        for error in ("database is locked", "not enough free disk space", "invalid signature", "mirror timed out"):
            with self.subTest(error=error):
                run = self.invoke(PACMAN_RESULT=37, PACMAN_ERROR=error)
                self.assertEqual(run.returncode, 37)
                self.assertIn("transaction", run.stdout)
                self.assertIn(error, run.stderr)
                self.assertIn("System update failed", run.stderr)
                self.assertNotIn("aur\n", run.stdout)
                self.assertNotIn("flatpak update\n", run.stdout)
                self.assertNotIn("finished", run.stdout)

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

    def test_help(self):
        self.assertIn("pacman", self.invoke("--help").stdout)
