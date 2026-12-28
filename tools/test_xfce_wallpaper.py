"""Xfce monitor changes during normal and safe-graphics boots."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "profile/airootfs/usr/lib/furros/xfce-wallpaper.sh"
DRIVER = r"""
set -u
source "$1" || exit 21
timeout() {
    shift
    case "$*" in
        'xfconf-query -c xfce4-desktop -l -v') printf '%s\n' "$PROPERTIES" ;;
        'xfconf-query -c xfwm4 -p /general/workspace_count') echo 2 ;;
        'xfconf-query -c xfce4-desktop -p '*)
            [[ $6 == -n && $7 == -t && $8 == string && $9 == -s ]] || return 23
            printf '%s=%s\n' "$5" "${10}" >> "$HOME/changes"
            [[ $FAIL == 0 ]] ;;
        'xrandr --query') printf '%s\n' "$OUTPUTS" ;;
        'wlr-randr') printf '%s\n' "$OUTPUTS" ;;
        'xfdesktop --reload') echo 1 >> "$HOME/reloads" ;;
        *) return 24 ;;
    esac
}
wlr-randr() { return 25; }
xfce_wallpaper "$2" "$HOME/default.png" "$HOME/wallpaper.conf"
"""


@unittest.skipUnless(os.name == "posix", "requires bash")
class ChangedOutput(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.stock = self.home / "default.png"
        self.stock.touch()
        self.saved = self.home / "my $(touch marker) = picture.png"
        self.saved.touch()
        self.new = "/backdrop/screen0/monitorNone-1/workspace"
        self.old = "/backdrop/screen0/monitorVirtual-1/workspace0/last-image"
        self.env = dict(PATH="/usr/bin:/bin", HOME=tmp.name, DISPLAY=":0", XDG_SESSION_TYPE="x11",
                        OUTPUTS="None-1 connected primary 1024x768+0+0\nDP-2 disconnected", FAIL="0")

    def observe(self, properties, mode="extend", code=0):
        proc = subprocess.run(["bash", "-c", DRIVER, "test", str(SCRIPT), mode], cwd=self.home, timeout=6,
                              capture_output=True, text=True, env=dict(self.env, PROPERTIES=properties))
        self.assertEqual(proc.returncode, code, proc.stderr)
        self.assertFalse((self.home / "marker").exists())
        changed, reloads = self.home / "changes", self.home / "reloads"
        if not changed.exists():
            self.assertFalse(reloads.exists())
            return []
        if not code:
            self.assertEqual(reloads.read_text().splitlines(), ["1"])
        return sorted(changed.read_text().splitlines())

    def wanted(self, img, count=2):
        return [f"{self.new}{i}/last-image={img}" for i in range(count)]

    def test_new_connector_keeps_managed_image(self):
        self.assertEqual(self.observe(f"{self.old} {self.stock}"), self.wanted(self.stock))

    def test_login_does_not_change_configured_workspaces(self):
        rows = [f"{self.old} {self.stock}", f"{self.new}0/image-style 0", f"{self.new}1/last-image {self.stock}"]
        self.assertEqual(self.observe("\n".join(rows)), [])

    def test_custom_path_is_not_shell_code(self):
        (self.home / "wallpaper.conf").write_text(f"WALLPAPER={self.saved}\nWALLPAPER_VIDEO=\n")
        self.assertEqual(self.observe(f"{self.old} {self.saved}"), self.wanted(self.saved))

    def test_untouched_custom_backdrop(self):
        self.assertEqual(self.observe(f"{self.old} {self.saved}"), [])

    def test_respect_cycle(self):
        rows = f"{self.old} {self.stock}\n{self.old.rsplit('/', 1)[0]}/backdrop-cycle-enable true"
        self.assertEqual(self.observe(rows), [])

    def test_never_populate_from_nothing_after_first_run(self):
        self.assertEqual(self.observe(""), [])

    def test_first_run_on_new_output(self):
        self.assertEqual(self.observe("", "first"), self.wanted(self.stock))

    def test_first_run_preserves_choices(self):
        rows = f"{self.new}0/last-image /path/custom.png\n{self.new}1/image-style 3"
        self.assertEqual(self.observe(rows, "first"), [])

    def test_explicit_selection_includes_new_connector(self):
        rows = f"{self.old} {self.saved}"
        self.assertEqual(self.observe(rows, "select"), self.wanted(self.stock) + [f"{self.old}={self.stock}"])

    def test_wayland_query_uses_active_outputs(self):
        self.env.update(XDG_SESSION_TYPE="wayland", OUTPUTS="None-1 sample\n  Enabled: yes\nDP-1\n  Enabled: no")
        self.assertEqual(self.observe(f"{self.old} {self.stock}"), self.wanted(self.stock, 4))

    def test_write_failure_reported(self):
        self.env["FAIL"] = "1"
        self.assertEqual(len(self.observe("", "select", 1)), 1)

    def test_bad_output(self):
        self.env["OUTPUTS"] = "bad/out connected 1200x900-1200+0"
        self.assertEqual(self.observe("", "select", 1), [])


if __name__ == "__main__":
    unittest.main()
