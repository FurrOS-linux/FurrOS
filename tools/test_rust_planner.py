"""Parity with the original package catalogue and disk planner."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src/installer"))
import catalog
import planner

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "src/installer/rust/target"))
BINARY = planner.BINARY if planner.BINARY.is_file() else (
    TARGET / "debug" / ("furros-installer-backend.exe" if os.name == "nt" else "furros-installer-backend"))


# Frozen reference for the 4.3.2 package selection rules.
def app_bundle_packages(plan, bundle):
    packages = [name for name in bundle["packages"] if not name.startswith("firefox-i18n-")]
    if "firefox" in packages:
        ff = {"ru": "firefox-i18n-ru", "pl": "firefox-i18n-pl", "es": "firefox-i18n-es-es"}.get(plan.get("ui_lang", "ru"))
        if ff:
            packages.append(ff)
    if "flatpak" in packages:
        packages += {"kde": ["discover"], "gnome": ["gnome-software"]}.get(plan["desktop"], [])
    return packages


def reference_packages(plan):
    import backend
    de = catalog.desktop(plan["desktop"])
    pk = list(catalog.BASE_PACKAGES) + list(de["packages"])
    kernel = plan.get("kernel", "linux")
    # Always keep the stock Arch kernel, even when Zen or LTS is selected.
    if kernel in ("linux-zen", "linux-lts"):
        pk.insert(pk.index("linux") + 1, kernel)
    if de["x11"]:
        pk += catalog.X11_PACKAGES
    for bundle in backend.selected_app_bundles(plan):
        pk += app_bundle_packages(plan, bundle)
    pk += backend.gpu_packages(plan)
    if plan.get("offline"):
        # Firmware updates can wait for a connection, and Nano is available for offline editing.
        pk = [package for package in pk if package not in ("fwupd", "vim")]
        pk.append("firefox")
    if de["id"] in catalog.VIDEO_DESKTOPS:
        # always, not only when a live wallpaper is picked in the installer: it can be picked later in the
        # wallpapers app (tester report 22.11: KDE, still wallpaper at install, live one later never moved).
        # mpvpaper / xwinwrap are AUR-only: shipped prebuilt and added in desktop_setup()
        pk += ["qt6-multimedia", "qt6-multimedia-ffmpeg"] if de["id"] == "kde" else ["mpv"]
    im = catalog.system_language(plan.get("locale", ""))[3]
    if im in catalog.INPUT_METHODS and de["id"] != "console":
        # CJK/Vietnamese: fonts for the script + the input method (configured in input_method())
        m = catalog.INPUT_METHODS[im]
        pk += m["fonts"]
        pk += ["ibus", m["ibus"][0]] if de["id"] == "gnome" else ["fcitx5", "fcitx5-configtool", "fcitx5-gtk", "fcitx5-qt", *m["fcitx5"]]
    if plan.get("encrypt"):
        pk.append("cryptsetup")
    if not backend.is_uefi() and not backend.DRY:
        pk.append("limine")  # the boot menu of PCs without UEFI (bootloader())
    seen, res = set(), []
    for p in pk:
        if p not in seen:
            seen.add(p)
            res.append(p)
    return res


@unittest.skipUnless(BINARY.is_file(), "build the Rust backend first")
class PlannerTests(unittest.TestCase):
    def setUp(self):
        change = patch.object(planner, "BINARY", BINARY)
        change.start()
        self.addCleanup(change.stop)
        self.plan = dict(mode="whole", disk="/dev/nvme0n1", desktop="kde", kernel="linux", apps=[])

    def test_desktop_profiles(self):
        for de in catalog.DESKTOPS:
            with self.subTest(desktop=de["id"]):
                result = planner.call("--desktop", dict(dm=de["dm"], desktop=de["id"], session="",
                                      default_session=de["session"], apps=[], virt="none", username="tester",
                                      autologin=False, kdeconnect="kdeconnect" in de["packages"]))
                required = {name for name, check in result["units"] if check}
                self.assertEqual(required, {"NetworkManager", "ufw"} | ({de["dm"]} if de["dm"] else set()))
                self.assertNotIn("Autologin", str(result["files"]))

    def test_bundle_effects(self):
        plan = dict(self.plan, desktop="xfce", ui_lang="ru", offline=False)
        baseline = set(planner.packages(plan, [], [], False))
        for bundle in catalog.APP_BUNDLES:
            with self.subTest(bundle=bundle["id"]):
                chosen = set(planner.packages(plan, [], [bundle], False))
                expected = planner.call("--bundle", dict(desktop="xfce", ui_lang="ru",
                                                         packages=bundle["packages"]))
                self.assertTrue(set(expected) <= chosen)
                if bundle["id"] == "browser-none":
                    self.assertFalse({"firefox", "chromium"} & chosen)
                else:
                    self.assertTrue(chosen - baseline)

    def test_login_and_optional_services(self):
        for de in catalog.DESKTOPS:
            with self.subTest(desktop=de["id"]):
                opts = dict(dm=de["dm"], desktop=de["id"], session="", default_session=de["session"],
                            apps=[], virt="qemu", username="tester", autologin=False, kdeconnect=False)
                base = planner.call("--desktop", opts)
                auto = planner.call("--desktop", dict(opts, autologin=True))
                self.assertEqual(base != auto, bool(de["dm"]))
                for choice, service in (("bluetooth", "bluetooth"), ("printing", "cups.socket")):
                    changed = planner.call("--desktop", dict(opts, apps=[choice]))
                    self.assertIn(service, dict(changed["units"]))
                    self.assertNotIn(service, dict(base["units"]))

    def test_locale_and_shortcut_effects(self):
        opts = dict(desktop="xfce", layouts=["us", "ru"], toggle="grp:alt_shift_toggle", locale="en_US.UTF-8")
        for code, _ in catalog.LOCALES:
            with self.subTest(locale=code):
                result = planner.call("--locale", dict(opts, locale=code))
                self.assertIn(code, result["generate"])
                self.assertEqual(result["files"]["/etc/locale.conf"].strip(), "LANG=" + code)
        for toggle, _ in catalog.LAYOUT_TOGGLES:
            with self.subTest(toggle=toggle):
                files = planner.call("--locale", dict(opts, toggle=toggle))["files"]
                self.assertIn(toggle, files["/etc/X11/xorg.conf.d/00-keyboard.conf"])
                self.assertIn("TOGGLE=" + toggle, files["/etc/furros/keyboard.conf"])

    def test_keyboard_catalogue(self):
        codes = sorted(catalog.KEYBOARD_CODES)
        for start in range(0, len(codes), 4):
            layouts = codes[start:start+4]
            kb, var = catalog.xkb_split(layouts)
            result = planner.call("--locale", dict(layouts=layouts, toggle="grp:alt_shift_toggle",
                                                   locale="ru_RU.UTF-8", desktop="kde"))
            self.assertEqual(result["files"]["/etc/furros/keyboard.conf"],
                             f"LAYOUTS={kb}\nVARIANTS={var}\nTOGGLE=grp:alt_shift_toggle\n")

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_failed_mount_records_only_acquired_resources(self):
        import backend
        actions = []

        def run(cmd, **kwargs):
            actions.append(cmd)
            if cmd[:2] == ["btrfs", "subvolume"]:
                raise backend.InstallError("subvolume failed")

        p = dict(self.plan, filesystem="btrfs", encrypt=True, encrypt_password="unused-value",
                 _mounted_target=None, _crypt_open=False)
        with (patch.object(backend, "run", side_effect=run), patch.object(backend, "require_unused_device"),
              patch.object(backend, "progress"), patch.object(planner, "call", wraps=planner.call) as calls):
            with self.assertRaisesRegex(backend.InstallError, "subvolume failed"):
                backend.make_filesystems(p, "/dev/vda1", "/dev/vda2", None)
            self.assertTrue(p["_crypt_open"])
            self.assertEqual(p["_mounted_target"], "/dev/mapper/cryptroot")
            self.assertNotIn("unused-value", repr(calls.call_args_list))
            self.assertNotIn("unused-value", repr(actions))
            self.assertFalse(any(cmd[0] == "mkfs.fat" for cmd in actions))

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_busy_cryptroot_prevents_wipe(self):
        import backend
        with (patch.object(backend, "DRY", False), patch.object(backend, "verify_installation_devices"),
              patch.object(backend, "step"), patch.object(Path, "exists", return_value=True),
              patch.object(backend, "run") as run):
            with self.assertRaises(backend.InstallError):
                backend.partition(dict(self.plan, encrypt=True))
            run.assert_not_called()

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_unavailable_ntfs_probe_stops_install(self):
        import backend
        with (patch.object(backend, "DRY", False), patch.object(backend, "run", return_value="/dev/vda2 ntfs"),
              patch.object(backend.shutil, "which", return_value=None)):
            with self.assertRaises(backend.InstallError):
                backend.check_windows_shut_down("/dev/vda")

    def test_manifest(self):
        file = "test-1-1-x86_64.pkg.tar.zst"
        digest = "a"*64
        line = f"FURROS-PACKAGE {file} {digest}"
        self.assertEqual(planner.call("--manifest", "notice\n"+line), {file: digest})
        with self.assertRaises(planner.PlanningError):
            planner.call("--manifest", line+"\n"+line.replace(digest, "b"*64))
        self.assertEqual(planner.call("--download-size", "FURROS-DOWNLOAD-SIZE 3000000000\n"*2), 6000000000)

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_package_snapshot_is_independent_of_the_preview_version(self):
        import backend
        with tempfile.TemporaryDirectory() as tmp, patch.object(backend, "SHARE", Path(tmp)):
            mirrorlist = Path(tmp)/"mirrorlist"
            mirrorlist.write_text("Server = https://furros.xyz/repo/x86_64\n")
            (Path(tmp)/"build-version").write_text("1.0-beta.4.3.2.1")
            (Path(tmp)/"repository-version").write_text("1.0-beta.4.3.2")
            backend.pin_project_mirrors(mirrorlist)
            self.assertEqual(mirrorlist.read_text(), "Server = https://furros.xyz/repo/1.0-beta.4.3.2/x86_64\n")

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_invalid_plan_does_not_start_installation(self):
        import backend
        import io
        import json
        with (patch.object(backend, "DRY", True), patch.object(backend, "INTERACTIVE", False),
              patch.object(backend, "installation_lock") as lock, patch.object(backend, "out"),
              patch.object(sys, "argv", ["backend.py"])):
            for change in (dict(_base_packages=["linux"]), dict(mode="unknown"),
                           dict(swap="unknown"), dict(layouts=[]), dict(apps=["missing"]),
                           dict(fullname="bad:name"), dict(lock_root="false"), dict(timezone=""), dict(hostname="-")):
                request = dict(self.plan, username="tester", password="temporary", **change)
                with patch.object(sys, "stdin", io.StringIO(json.dumps(request))):
                    self.assertEqual(backend.main(), 2)
            lock.assert_not_called()

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_shrink_preflight(self):
        import backend
        for unit in (512, 4096):
            aligned = 2**20 // unit
            backend.check_shrink_gap(aligned, 40 << 30, 20 << 30, unit)
            with self.assertRaises(backend.InstallError):
                backend.check_shrink_gap(aligned + 1, 40 << 30, 20 << 30, unit)
            backend.check_shrink_gap(aligned + 1, 40 << 30, 19 << 30, unit)

    def test_alignment_at_threshold(self):
        for unit in (1, 512, 4096):
            mib = 2**20 // unit
            minimum = catalog.FURROS_MIN // unit
            start = minimum + 2*mib
            gaps = [(1, minimum + 1), (start, start + minimum - 1)]
            self.assertEqual(planner.largest_gap(gaps, unit), gaps[1])
            self.assertEqual(planner.largest_gap([], unit), (0, -1))
            self.assertEqual(planner.largest_gap([(1, mib - 1)], unit), (0, -1))

    def test_manual_confirmation_and_uefi(self):
        p = dict(self.plan, mode="manual", encrypt=True, root_part="/dev/vda3",
                 boot_part="/dev/vda2", esp="/dev/vda1")
        with self.assertRaises(planner.PlanningError):
            planner.validate(p, True)
        p["manual_luks_format"] = [p["root_part"], p["boot_part"]]
        self.assertEqual(planner.validate(p, True)["targets"], ["/dev/vda3", "/dev/vda2", "/dev/vda1"])
        with self.assertRaises(planner.PlanningError):
            planner.validate(p, False)

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_backend_accepts_exact_manual_confirmation(self):
        import backend
        plan = dict(self.plan, mode="manual", encrypt=True, root_part="/dev/vda3",
                    boot_part="/dev/vda2", esp="/dev/vda1", username="tester", password="temporary",
                    encrypt_password="temporary", manual_luks_format=["/dev/vda3", "/dev/vda2"])
        with patch.object(backend, "DRY", True):
            backend.validate_plan(plan)
            with self.assertRaises(backend.InstallError):
                backend.validate_plan(dict(plan, manual_luks_format=list(reversed(plan["manual_luks_format"]))))

    def test_bad_options(self):
        for changes in (dict(offline=True), dict(offline="false"), dict(apps=["unknown"]),
                        dict(swap="unknown"), dict(swap_size_mb=True), dict(kernel=None),
                        dict(layouts=[]), dict(layouts="us"), dict(layouts=["missing"]),
                        dict(filesystem="invalid"), dict(ui_lang="invalid"),
                        dict(desktop="missing"), dict(live_apps=["browser-chromium"]),
                        dict(mode="alongside", esp="/dev/nvme0n1p1", shrink={"part": "/dev/nvme0n1p2",
                                                                             "bytes": 20_000_000_000})):
            with self.subTest(changes=changes), self.assertRaises(planner.PlanningError):
                planner.validate(dict(self.plan, **changes), True)

    def test_no_credentials_in_request(self):
        with patch.object(planner, "call") as call:
            planner.validate(dict(self.plan, password="unused-value", encrypt_password="unused-value"), True)
        self.assertNotIn("unused-value", repr(call.call_args))

    def test_offline(self):
        plan = dict(self.plan, offline=True, desktop="xfce", live_apps=["browser-chromium"])
        self.assertEqual(planner.validate(plan, False)["kernel"], "linux")
        packages = planner.packages(plan, catalog.OFFLINE_GRAPHICS, [], True)
        self.assertIn("limine", packages)
        self.assertIn("firefox", packages)
        self.assertNotIn("vim", packages)

    @unittest.skipUnless(sys.platform == "linux", "the reference backend uses Linux system APIs")
    def test_package_parity(self):
        import backend
        with patch.object(backend, "DRY", True):
            for desktop in catalog.DESKTOPS:
                for kernel in sorted(catalog.KERNEL_IDS):
                    for lang, locale in (("ru", "ru_RU.UTF-8"), ("es", "zh_CN.UTF-8"),
                                         ("pl", "ja_JP.UTF-8"), ("en", "en_US.UTF-8")):
                        p = dict(self.plan, desktop=desktop["id"], locale=locale, kernel=kernel,
                                 ui_lang=lang, apps=[b["id"] for b in catalog.APP_BUNDLES], encrypt=True)
                        with self.subTest(desktop=p["desktop"], kernel=kernel, lang=lang):
                            self.assertEqual(backend.packages_for(p), reference_packages(p))
            p = dict(self.plan, offline=True, desktop="xfce")
            self.assertEqual(backend.packages_for(p), reference_packages(p))
