import struct
import sys
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_once as once
import furros_dl_live as live


class OnceTests(unittest.TestCase):
    def setUp(self):
        self.data = {"BootOrder": b"\x00\xf4", "SecureBoot": b"\0", "BootF401": b"other"}
        self.fw = Mock(get=self.data.get, put=self.data.__setitem__)
        self.reboot = Mock()

    def test_device_path(self):
        entry = once.option(dict(unit=512, size=104857600, offset=1048576, number=1,
                                 esp="00112233-4455-6677-8899-aabbccddeeff"))
        flags, length = struct.unpack_from("<IH", entry)
        self.assertEqual(flags, 1)
        self.assertEqual(entry[-length:][:8], b"\4\1*\0\1\0\0\0")
        self.assertEqual(entry[-length:][24:28], b"\x33\x22\x11\x00")
        self.assertTrue(entry.endswith("\\EFI\\FurrOS-Live\\live.efi\0".encode("utf-16le")+b"\x7f\xff\4\0"))

    def test_no_overwrite(self):
        once.restart(self.fw, b"installer", self.reboot)
        self.assertEqual(self.data["BootNext"], b"\x02\xf4")
        self.assertEqual(self.data["BootF402"], b"installer")
        self.assertEqual(self.data["BootF401"], b"other")
        self.assertEqual(self.data["BootOrder"], b"\x00\xf4")
        self.reboot.assert_called_once()

    def test_policy(self):
        for key, value in (("SecureBoot", b"\1"), ("BootNext", b"\0\0")):
            with patch.dict(self.data, {key: value}):
                with self.assertRaises(ValueError):
                    once.restart(self.fw, b"installer", self.reboot)
        self.reboot.assert_not_called()

    def test_abort(self):
        self.reboot.side_effect = OSError()
        with self.assertRaises(OSError):
            once.restart(self.fw, b"installer", self.reboot)
        self.assertIsNone(self.data["BootNext"])
        self.assertIsNone(self.data["BootF402"])

    def test_abort_reports_unconfirmed_firmware_recovery(self):
        def put(name, value):
            if value is not None:
                self.data[name] = value

        self.fw.put = Mock(side_effect=put)
        self.reboot.side_effect = OSError()
        with self.assertRaises(once.RecoveryIncomplete):
            once.restart(self.fw, b"installer", self.reboot)
        self.assertEqual(self.data["BootNext"], b"\x02\xf4")
        self.assertEqual(self.data["BootF402"], b"installer")
        self.assertEqual(self.data["BootOrder"], b"\x00\xf4")

    def test_release_no_resize(self):
        import hashlib
        header = live.MARKER + b" furros_keep_windows=$fid\nexit\n" + b" "*54
        with (patch.object(live, "HEADER") as template, patch.object(live, "DIRECT", True),
              patch.object(live, "HEADER_SHA", hashlib.sha256(header).hexdigest())):
            template.read_bytes.return_value = header
            guid = live.MARKER.decode()
            result = live.live_efi(None, guid)
            self.assertEqual(len(result), len(header))
            self.assertIn(b" furros.live=safe\n", result)
            self.assertNotIn(b"resize", result)
            with self.assertRaises(ValueError):
                live.live_efi(None, guid, 500)

    def test_desktop_unlocked_and_in_ram(self):
        import hashlib
        header = live.MARKER + b" copytoram=y furros_keep_windows=$fid\nexit\n" + b" "*54
        with (patch.object(live, "HEADER") as template, patch.object(live, "DIRECT", True),
              patch.object(live, "HEADER_SHA", hashlib.sha256(header).hexdigest())):
            template.read_bytes.return_value = header
            guid = live.MARKER.decode()
            result = live.live_efi(None, guid, desktop=True)
            self.assertEqual(len(result), len(header))
            self.assertIn(b"copytoram=y", result)
            for flag in (b"furros_keep_windows", b"furros.live=safe", b"furros_resize_gib"):
                self.assertNotIn(flag, result)
            with self.assertRaises(ValueError):
                live.live_efi(None, guid, 500, desktop=True)

    def test_refuse_restart_into_previous_mode(self):
        with (patch.object(live, "DIRECT", True), patch.object(live, "single") as single,
              patch.object(live, "live_efi", return_value=b"desktop"), patch.object(live, "direct") as direct):
            single.return_value.read_bytes.return_value = b"previous"
            self.assertEqual(live.desktop_boot(None, live.SIZE, "guid", None, "ru", "--restart-live"), 2)
            direct.assert_not_called()
