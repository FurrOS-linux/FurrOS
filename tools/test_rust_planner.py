"""Parity with the original package catalogue and disk planner."""
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/furros_data"))
import catalog
import installer_cli as planner

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "src/installer/rust/target"))
BINARY = planner.BINARY if planner.BINARY.is_file() else (
    TARGET / "debug" / ("furros-installer-backend.exe" if os.name == "nt" else "furros-installer-backend"))


# Frozen reference for the 4.3.2 package selection rules.
def app_bundle_packages(plan, bundle):
    packages = [name for name in bundle["packages"] if not name.startswith("firefox-i18n-")]
    if "firefox" in packages:
        ff = {"ru": "firefox-i18n-ru", "pl": "firefox-i18n-pl", "es": "firefox-i18n-es-es", "de": "firefox-i18n-de"}.get(plan.get("ui_lang", "ru"))
        if ff:
            packages.append(ff)
    if "flatpak" in packages:
        packages += {"kde": ["discover"], "gnome": ["gnome-software"]}.get(plan["desktop"], [])
    return packages


def reference_packages(plan):
    de = catalog.desktop(plan["desktop"])
    pk = list(catalog.BASE_PACKAGES) + list(de["packages"])
    kernel = plan.get("kernel", "linux")
    # Always keep the stock Arch kernel, even when Zen or LTS is selected.
    if kernel in ("linux-zen", "linux-lts"):
        pk.insert(pk.index("linux") + 1, kernel)
    if de["x11"]:
        pk += catalog.X11_PACKAGES
    for bundle in (b for b in catalog.APP_BUNDLES if b["id"] in plan["apps"]):
        pk += app_bundle_packages(plan, bundle)
    pk += catalog.OFFLINE_GRAPHICS if plan.get("offline") else ["mesa"]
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

    def test_manifest(self):
        file = "test-1-1-x86_64.pkg.tar.zst"
        digest = "a"*64
        line = f"FURROS-PACKAGE {file} {digest}"
        self.assertEqual(planner.call("--manifest", "notice\n"+line), {file: digest})
        with self.assertRaises(planner.PlanningError):
            planner.call("--manifest", line+"\n"+line.replace(digest, "b"*64))
        self.assertEqual(planner.call("--download-size", "FURROS-DOWNLOAD-SIZE 3000000000\n"*2), 6000000000)

    def test_invalid_plan_does_not_start_installation(self):
        plan = dict(self.plan, username="tester", password="temporary", layouts=["us"])
        planner.call("--preflight", plan)
        for change in (dict(_base_packages=["linux"]), dict(mode="unknown"),
                       dict(swap="unknown"), dict(layouts=[]), dict(apps=["missing"]),
                       dict(fullname="bad:name"), dict(lock_root="false"), dict(timezone=""), dict(hostname="-")):
            with self.subTest(change=change), self.assertRaises(planner.PlanningError):
                planner.call("--preflight", dict(plan, **change))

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

        with self.assertRaises(planner.PlanningError):
            planner.validate(dict(p, manual_luks_format=list(reversed(p["manual_luks_format"]))), True)

    def test_live_selection(self):
        plan = dict(self.plan, offline=True, desktop="xfce", live_apps=["bypass-zapret2", "bypass-tgwsproxy"])
        planner.validate(plan, True)
        with self.assertRaises(planner.PlanningError):
            planner.validate(dict(plan, live_apps=["unlisted-package"]), True)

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

    def test_package_parity(self):
        def selected(p):
            return planner.call("--selected-packages", dict(plan=p, gpu=["mesa"], bios=False, bundles=p["apps"]))

        for desktop in catalog.DESKTOPS:
            for kernel in sorted(catalog.KERNEL_IDS):
                for lang, locale in (("ru", "ru_RU.UTF-8"), ("es", "zh_CN.UTF-8"),
                                     ("pl", "ja_JP.UTF-8"), ("en", "en_US.UTF-8")):
                    p = dict(self.plan, desktop=desktop["id"], locale=locale, kernel=kernel,
                             ui_lang=lang, apps=[b["id"] for b in catalog.APP_BUNDLES], encrypt=True)
                    with self.subTest(desktop=p["desktop"], kernel=kernel, lang=lang):
                        self.assertEqual(selected(p), reference_packages(p))
        p = dict(self.plan, offline=True, desktop="xfce")
        self.assertEqual(selected(p), reference_packages(p))
