"""Verify Windows USB write and repair paths without accessing a block device."""

import ctypes
import hashlib
import io
from contextlib import contextmanager
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, call, patch

if sys.platform == "win32":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    import furros_dl_winusb as usb


@unittest.skipUnless(sys.platform == "win32", "Windows raw writer")
class WindowsUsbTests(unittest.TestCase):
    SECTOR = 512
    VERIFY_BLOCK = 32 * 1024
    DATA = bytes(range(256)) * 320  # Two verification blocks and one short final block.

    def test_write_all_retries_aligned_short_write(self):
        target = object()
        data = bytes(self.SECTOR * 3)
        with patch.object(usb, "write_device", side_effect=[self.SECTOR, self.SECTOR * 2]) as write:
            usb.write_all(target, data, 4096, self.SECTOR)
        self.assertEqual(write.call_args_list, [call(target, data), call(target, data[self.SECTOR:])])

    def test_write_all_rejects_invalid_counts(self):
        for invalid_count in (0, 1, self.SECTOR * 2):
            with self.subTest(written=invalid_count):
                with patch.object(usb, "write_device", side_effect=[self.SECTOR, invalid_count]) as write:
                    with self.assertRaisesRegex(usb.USBWriteError, r"USB write at byte 4608"):
                        usb.write_all(object(), bytes(self.SECTOR * 2), 4096, self.SECTOR)
                self.assertEqual(write.call_count, 2)

    def test_reopen_retries_transient_winerror_433(self):
        selected = {"number": 123}
        target = object()

        @contextmanager
        def reconnected():
            yield target, Mock(), Mock()

        gone = ctypes.WinError(usb.ERROR_NO_SUCH_DEVICE)
        with patch.object(usb, "locked_usb", side_effect=[gone, reconnected()]) as open_target:
            with patch.object(usb.time, "sleep") as pause:
                with usb.reopen_usb(selected) as (reopened, _, _):
                    self.assertIs(reopened, target)
        self.assertEqual(open_target.call_args_list, [call(selected), call(selected)])
        pause.assert_called_once_with(0.5)

    def test_write_winerror_433_reopens_and_restarts_without_layout_reset(self):
        data = self.DATA
        selected = {"number": 123}
        progress = Mock()
        reset_layout = Mock()
        refresh = Mock()
        native_write = usb.write_device

        with tempfile.TemporaryFile(buffering=0) as target:
            @contextmanager
            def open_target(disk):
                self.assertEqual(disk, selected)
                yield target, reset_layout, refresh

            def unplug_then_write(stream, block):
                if write.call_count == 2:
                    raise ctypes.WinError(usb.ERROR_NO_SUCH_DEVICE)
                return native_write(stream, block)

            with patch.multiple(usb, CHUNK=1024, USB_VERIFY_BLOCK=self.VERIFY_BLOCK):
                blocks = []
                source = io.BytesIO(data)
                expected = usb.stream_hash(source, len(data), "check", Mock(), blocks)
                source.seek(0)
                with patch.object(usb, "locked_usb", side_effect=open_target) as first:
                    with patch.object(usb, "reopen_usb", side_effect=open_target) as reopen:
                        with patch.object(usb, "write_device", side_effect=unplug_then_write) as write:
                            usb.write_and_verify(source, selected, len(data), expected, progress, self.SECTOR, blocks)
            target.seek(0)
            self.assertEqual(target.read(), data)

        first.assert_called_once_with(selected)
        reopen.assert_called_once_with(selected)
        reset_layout.assert_not_called()
        refresh.assert_called_once_with()
        self.assertIn(call("reopen-usb", 0, len(data), 0), progress.call_args_list)

    def test_hash_and_repair_only_corrupt_blocks_of_regular_file(self):
        data = self.DATA
        source = io.BytesIO(data)
        blocks = []
        block_size = self.VERIFY_BLOCK
        written = []
        native_write = usb.write_device

        def record_write(stream, block):
            written.append((stream.tell(), len(block)))
            return native_write(stream, block)

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "incomplete.bin"
            corrupted = bytearray(data)
            corrupted[0] ^= 0xFF
            corrupted[2 * block_size] ^= 0xFF
            path.write_bytes(corrupted)
            progress = Mock()
            with patch.object(usb, "USB_VERIFY_BLOCK", block_size):
                expected = usb.stream_hash(source, len(data), "check", Mock(), blocks)
                self.assertEqual(expected, hashlib.sha256(data).hexdigest())
                self.assertEqual(blocks, [hashlib.sha256(data[i:i + block_size]).digest()
                                          for i in range(0, len(data), block_size)])
                with path.open("r+b", buffering=0) as target:
                    offsets = usb.verify_usb(target, len(data), expected, blocks, Mock())
                    self.assertEqual(offsets, [0, 2 * block_size])
                    with patch.object(usb, "write_device", side_effect=record_write):
                        usb.repair_usb(source, target, len(data), offsets, progress, self.SECTOR)
                    self.assertEqual(usb.verify_usb(target, len(data), expected, blocks, Mock()), [])
                repaired = sum(length for _, length in written)
                self.assertEqual(repaired, len(data) - block_size)
                self.assertEqual(progress.call_args, call("repair-usb", repaired, repaired, 0))
                self.assertEqual(path.read_bytes(), data)
                self.assertEqual(written[-1], (0, 34 * self.SECTOR))

    def test_stream_hash_rejects_truncated_file(self):
        source = io.BytesIO(bytes(self.SECTOR))
        with self.assertRaisesRegex(OSError, r"Unexpected end of stream at byte 512"):
            usb.stream_hash(source, self.SECTOR * 2, "verify-usb", Mock(), [])

    def test_persistent_mismatch_reports_bad_block_without_refresh(self):
        source = io.BytesIO(self.DATA)
        blocks = []
        block_size = self.VERIFY_BLOCK
        refresh = Mock()
        write_image = usb.write_image
        repair_usb = usb.repair_usb

        with tempfile.TemporaryFile(buffering=0) as target:
            @contextmanager
            def open_target(_disk):
                yield target, Mock(), refresh

            def corrupt_after(operation):
                def unstable_write(*args):
                    operation(*args)
                    target.seek(block_size + 1)
                    target.write(b"\xff")
                return unstable_write

            with patch.object(usb, "USB_VERIFY_BLOCK", block_size):
                expected = usb.stream_hash(source, len(self.DATA), "check", Mock(), blocks)
                source.seek(0)
                with patch.multiple(usb, locked_usb=open_target, reopen_usb=open_target,
                                    write_image=corrupt_after(write_image), repair_usb=corrupt_after(repair_usb)):
                    with self.assertRaisesRegex(usb.DLError, rf"Bad blocks: 1.*byte {block_size}"):
                        usb.write_and_verify(source, {}, len(self.DATA), expected, Mock(), self.SECTOR, blocks)
        refresh.assert_not_called()


if __name__ == "__main__":
    unittest.main()
