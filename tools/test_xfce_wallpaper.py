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
xfce_wallpaper "$2" "$HOME/default.png" "$HOME/wallpaper.conf" "$HOME/share"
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

    def install_yuki(self, duo=True):
        share = self.home / "share"
        art = share / "backgrounds/furros" / ("furros-yuki-danyok.png" if duo else "furros-yuki.png")
        art.parent.mkdir(parents=True)
        art.touch()
        self.stock.unlink()
        self.stock.symlink_to(art)
        package = "FurrOS-YukiDanyok" if duo else "FurrOS-Yuki"
        images = share / "wallpapers" / package / "contents/images"
        images.mkdir(parents=True)
        for width in (1350, 1440, 1728):
            (images / f"{width}x1080.png").write_bytes(b"fixture")
        return images

    def test_x11_layout_per_connector_keeps_widescreen_and_inactive_outputs(self):
        images = self.install_yuki()
        self.env["OUTPUTS"] += ("\nHDMI-1 connected 1920x1080-1920+0"
                                "\nDP-3 connected 1280x1024+1024+0"
                                "\neDP-1 connected 1920x1200+2304+0")
        expected = [f"{self.old}={self.stock}"]
        for output, img in (("None-1", images / "1440x1080.png"), ("HDMI-1", self.stock),
                            ("DP-3", images / "1350x1080.png"), ("eDP-1", images / "1728x1080.png")):
            expected += [s.replace("None-1", output) for s in self.wanted(img)]
        self.assertEqual(self.observe(f"{self.old} {self.saved}", "select"), sorted(expected))

    def test_existing_variant_allows_new_output_without_resetting_workspaces(self):
        images = self.install_yuki(duo=False)
        rows = f"{self.old} {images / '1728x1080.png'}\n{self.new}0/image-style 3"
        self.assertEqual(self.observe(rows), self.wanted(images / "1440x1080.png")[1:])

    def test_missing_layout_falls_back_to_original(self):
        (self.install_yuki() / "1440x1080.png").unlink()
        self.assertEqual(self.observe("", "first"), self.wanted(self.stock))

    def test_same_connector_changes_mode_but_keeps_manual_fit(self):
        images = self.install_yuki()
        rows = [f"{self.new}{i}/last-image {images / '1728x1080.png'}" for i in range(2)]
        rows.append(f"{self.new}1/image-style 4")
        self.assertEqual(self.observe("\n".join(rows)), self.wanted(images / "1440x1080.png")[:1])

    def test_nominal_ratio_is_idempotent(self):
        images = self.install_yuki(duo=False)
        rows = [f"{self.new}{i}/last-image {images / '1440x1080.png'}" for i in range(2)]
        self.assertEqual(self.observe("\n".join(rows)), [])

    def test_layout_never_overrides_an_unrelated_saved_wallpaper(self):
        images = self.install_yuki()
        rows = f"{self.old} {images / '1728x1080.png'}\n{self.new}0/last-image {self.saved}"
        self.assertEqual(self.observe(rows), [])

    def test_wayland_current_mode_and_disabled_output(self):
        images = self.install_yuki()
        self.env.update(XDG_SESSION_TYPE="wayland", OUTPUTS=(
            "None-1 panel\n  Enabled: yes\n  Modes:\n    1920x1080 px (preferred)\n"
            "    1280x800 px (current)\nDP-1\n  Enabled: no\n    1280x1024 px (current)"))
        self.assertEqual(self.observe("", "first"), self.wanted(images / "1728x1080.png", 4))

    def test_user_wallpaper_with_same_name_and_command_in_monitor_data(self):
        self.install_yuki()
        custom = self.home / "furros-yuki-danyok.png"
        custom.touch()
        (self.home / "wallpaper.conf").write_text(f"WALLPAPER={custom}\n")
        self.env["OUTPUTS"] = "None-1 connected 1280x1024+0+0  $(touch marker)"
        self.assertEqual(self.observe(f"{self.old} {custom}"), self.wanted(custom))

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
