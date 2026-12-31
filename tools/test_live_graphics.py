"""Live graphics paths must stay usable if one X11 driver fails."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent


class LiveEntries(unittest.TestCase):
    def test_graphics_choices(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = "archisobasedir=arch quiet splash loglevel=3 archisosearchuuid=TEST"
            bios = root / "syslinux/archiso_sys-linux.cfg"
            efi = root / "efiboot/loader/entries/01-archiso-linux.conf"
            grub = root / "grub/grub.cfg"
            loop = root / "grub/loopback.cfg"
            for p in (bios, efi, grub):
                p.parent.mkdir(parents=True)
            bios.write_text(f"LABEL arch\n  MENU LABEL FurrOS\n  LINUX /vmlinuz-linux\n  INITRD /initramfs-linux.img\n  APPEND {base}\n\nLABEL memtest\n")
            efi.write_text(f"title FurrOS\nsort-key 01\nlinux /vmlinuz-linux\ninitrd /initramfs-linux.img\noptions {base}\n")
            for p in (grub, loop):
                p.write_text('menuentry "FurrOS" --id \'archlinux\' {\n'
                             f'  linux /vmlinuz-linux {base} img_loop=$iso_path\n'
                             '  initrd /initramfs-linux.img\n}\n')
            subprocess.run([sys.executable, TOOLS / "live_safe_entries.py", root],
                           capture_output=True, check=True)
            entries = sorted(efi.parent.glob("*.conf"))
            self.assertEqual(len(entries), 7)
            for entry in entries[-2:]:
                self.assertTrue(entry.read_text().startswith("architecture IA32\n"))
            self.assertIn("sort-key 08", entries[-1].read_text())
            self.assertIn("linux /vmlinuz-linux-lts\n", entries[-1].read_text())
            self.assertIn("initrd /initramfs-linux-lts.img\n", entries[-1].read_text())
            self.assertNotIn("efi=noruntime", bios.read_text())
            self.assertIn("linux-lts", (REPO / "profile/packages.extra").read_text().splitlines())
            self.assertIn("LABEL memtest", bios.read_text())
            for text in [p.read_text() for p in (bios, grub, loop)] + [
                    "\n".join(p.read_text() for p in entries)]:
                with self.subTest(menu=text[:16]):
                    opts = [s for s in text.splitlines() if "archisobasedir=" in s]
                    if text.startswith("LABEL"):
                        self.assertEqual(len(opts), 5)
                    else:
                        self.assertEqual(len(opts), 7)
                        for option in opts[-2:]:
                            self.assertIn("efi=noruntime", option)
                        self.assertEqual(text.count("efi=noruntime"), 2)
                    pairs = 1 if text.startswith("LABEL") else 2
                    self.assertEqual(text.count("/vmlinuz-linux-lts"), pairs)
                    self.assertEqual(text.count("/initramfs-linux-lts.img"), pairs)
                    self.assertNotIn("nomodeset", opts[-1])
                    self.assertNotIn("furros.live=safe", opts[-1])
                    self.assertIn(base, opts[0])
                    self.assertNotIn("furros.live=safe", opts[0])
                    self.assertNotIn("nomodeset", opts[1])
                    self.assertIn("nomodeset", opts[2])
                    self.assertIn("systemd.unit=multi-user.target", opts[3])
                    self.assertNotIn("furros.live=safe", opts[3])
                    for s in opts[1:3]:
                        self.assertIn("furros.live=safe", s)
                    for s in opts[1:]:
                        self.assertIn("archisosearchuuid=TEST", s)
                        self.assertIn("plymouth.enable=0", s)
                        self.assertNotRegex(s, r"\b(quiet|splash|loglevel=)")
                    if "menuentry" in text:
                        self.assertEqual(text.count("img_loop=$iso_path"), 7)
                        self.assertEqual(text.count("initrd /initramfs"), 7)
                        self.assertIn('if [ "$grub_platform" = efi -a "$grub_cpu" = i386 ]; then', text)

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses bash")
    def test_graphics_network_uses_only_the_live_language(self):
        launcher = (TOOLS / "live-graphics.sh").read_text()
        function = "network() {" + launcher.split("network() {", 1)[1].split("\n}", 1)[0] + "\n}"
        with tempfile.TemporaryDirectory() as tmp:
            command = Path(tmp, "nmtui")
            command.write_text('#!/bin/sh\nprintf "%s|%s|%s|%s" "$1" "$LANG" "$LC_ALL" "$LANGUAGE"\n')
            command.chmod(0o755)
            env = dict(os.environ, XDG_RUNTIME_DIR=tmp, LANGUAGE="ru", LANG="C", LC_ALL="C",
                       PATH=tmp + os.pathsep + os.environ["PATH"])
            for code, locale in [(None, None), ("ru", "ru_RU"), ("en", "en_US"),
                                 ("de", "de_DE"), ("pl", "pl_PL"), ("es", "es_ES"),
                                 ("zz", None), ("en-US", None), ("", None)]:
                with self.subTest(code=code):
                    if code is not None:
                        Path(tmp, "furros-live-language").write_text(code + "\n")
                    result = subprocess.run(["bash", "-uc", function + "\nnetwork"], check=True,
                                            env=env, capture_output=True, text=True)
                    expected = f"{locale}.UTF-8|{locale}.UTF-8|" if locale else "C|C|ru"
                    self.assertEqual(result.stdout, "connect|" + expected)

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses bash")
    def test_live_menu_restarts_only_while_x_is_available_and_limits_failures(self):
        launcher = (TOOLS / "live-graphics.sh").read_text()
        loop = "rapid=0\n" + launcher.split("rapid=0\n", 1)[1]
        script = """
sleep() { :; }
timeout() { [[ $1 == 4 && $2 == xrandr && $3 == --query && $DISPLAY_OK == yes ]]; }
terminal() { echo "$*"; return 1; }
""" + loop.replace("/usr/bin/xfce4-terminal", "terminal")
        for display, count in (("yes", 3), ("no", 1)):
            with self.subTest(display=display):
                env = dict(os.environ, DISPLAY_OK=display)
                result = subprocess.run(["bash", "-uc", script, "launcher"], env=env,
                                        capture_output=True, check=True, text=True, timeout=4)
                self.assertEqual(result.stdout.splitlines(),
                                 ["--disable-server -x launcher --menu"] * count)

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses bash")
    def test_ia32_variable_failure_is_not_triggered_by_normal_registration(self):
        live = (REPO / "profile/airootfs/usr/local/bin/furros-liveuser").read_text()
        script = live[live.index("    # The kernel can mount efivarfs"):live.index("    if grep -qFw")]
        script = script.replace("/sys/firmware/efi/fw_platform_size", "width")
        script = script.replace("/run/furros-ia32-runtime-error", "flag")
        fault = "efivars: get_next_variable: status=8000000000000002"
        for width, line, failed in (("32", fault, True), ("64", fault, False),
                                    ("32", "efivars: Registered efivars operations", False),
                                    ("32", "", False), ("", fault, False)):
            with self.subTest(width=width, line=line), tempfile.TemporaryDirectory() as tmp:
                if width:
                    Path(tmp, "width").write_text(width + "\n")
                subprocess.run(["bash", "-eu", "-c", 'dmesg() { echo "$MSG"; }\n' + script],
                               env=dict(os.environ, MSG=line), cwd=tmp, check=True)
                self.assertEqual(Path(tmp, "flag").exists(), failed)

    def test_session_and_helpers(self):
        arch = REPO / "profile/airootfs/usr/local/bin/furros-liveuser"
        ubuntu = REPO / "ubuntu/overlay/usr/local/bin/furros-liveuser"
        for p in (ubuntu, arch):
            self.assertIn("LIBGL_ALWAYS_SOFTWARE=1", p.read_text())
            self.assertIn("openbox --startup /usr/local/bin/furros-live-graphics", p.read_text())
        config = next(s for s in arch.read_text().splitlines() if "live-safe.conf " in s)
        self.assertGreater(config.split("/")[-1].split()[0], "furros.conf")
        for p in (TOOLS / "build.sh", REPO / "ubuntu/build.sh"):
            for name in ("furros-live-graphics", "furros-live-report"):
                self.assertIn(f'"$AIR/usr/local/bin/{name}"', p.read_text())
        self.assertIn("xorg-xrandr", (REPO / "profile/packages.extra").read_text().splitlines())

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses bash and coreutils")
    def test_enable_only_when_all_connected_outputs_are_off(self):
        helper = REPO / "profile/airootfs/usr/lib/furros/x11-output.sh"
        script = helper.read_text() + """
xrandr() {
    case "$1" in
        --query) printf '%s\\n' "$XR_STATE"; return "$XR_RC" ;;
        --auto) echo enable ;;
        *) exit 10 ;;
    esac
}
export -f xrandr
timeout() { shift; "$@"; }
furros_enable_output
"""
        off = "HDMI-1 connected (normal left inverted right x axis y axis)"
        for state, rc, enable in (
            (off, 0, True),
            ("None-1 connected (normal)\n   1920x1200    60.00 +", 0, True),
            ("DP-1 disconnected\n" + off, 0, True),
            ("DP-1 disconnected", 0, False),
            (off, 1, False),
            ("DP-1 unknown connection 1024x768+0+0\n" + off, 0, False),
            ("HDMI-1 disconnected 1024x768+0+0\n" + off, 0, False),
            ("", 0, False),
            (off + "\nDP-1 connected primary 1024x768+0+0", 0, False),
            ("DVI-1 connected 1280x720-1280+0\n" + off, 0, False),
        ):
            with self.subTest(state=state, rc=rc):
                env = dict(os.environ, XR_STATE=state, XR_RC=str(rc))
                p = subprocess.run(["bash", "-c", script], env=env, text=True,
                                   capture_output=True, check=True)
                self.assertEqual(p.stdout.strip(), "enable" if enable else "")

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses bash")
    def test_installed_guard(self):
        helper = REPO / "profile/airootfs/usr/lib/furros/x11-output.sh"
        script = helper.read_text() + """
furros_enable_output() { echo check; }
sleep() { :; }
furros_safe_session "$1"
"""
        for options, display, kind, wayland, expected in (
                ("quiet nomodeset", ":0", "x11", "", 5),
                ("nomodeset quiet", ":0", "", "", 5),
                ("foo=nomodeset", ":0", "x11", "", 0),
                ("nomodeset", "", "x11", "", 0),
                ("nomodeset", ":0", "wayland", "", 0),
                ("nomodeset", ":0", "x11", "wayland-0", 0),
                ("quiet splash", ":0", "x11", "", 0)):
            with self.subTest(options=options, display=display, kind=kind, wayland=wayland):
                env = dict(os.environ, DISPLAY=display, XDG_SESSION_TYPE=kind, WAYLAND_DISPLAY=wayland)
                p = subprocess.run(["bash", "-c", script, "--", options], env=env, text=True,
                                   capture_output=True, check=True)
                self.assertEqual(p.stdout.splitlines(), ["check"] * expected)
