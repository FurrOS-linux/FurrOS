"""Schedule a verified loader on the Windows ESP for a single restart."""
import ctypes
import struct
import uuid

GLOBAL = "{8BE4DF61-93CA-11D2-AA0D-00E098032B8C}"


class RecoveryIncomplete(RuntimeError):
    """Firmware would not confirm that the one-time setup was undone."""


def option(info):
    unit, start, size, number = (info[key] for key in ("unit", "offset", "size", "number"))
    if (unit not in (512, 4096) or min(start, size, number) <= 0 or start % unit or size % unit
            or not uuid.UUID(info["esp"]).int):
        raise ValueError("ESP geometry")
    hd = struct.pack("<BBHIQQ16sBB", 4, 1, 42, number, start//unit, size//unit,
                     uuid.UUID(info["esp"]).bytes_le, 2, 2)
    name = "\\EFI\\FurrOS-Live\\live.efi\0".encode("utf-16le")
    path = hd + struct.pack("<BBH", 4, 4, len(name)+4) + name + b"\x7f\xff\x04\x00"
    return struct.pack("<IH", 1, len(path)) + "FurrOS Installer\0".encode("utf-16le") + path


class Firmware:
    """Process-local privilege. Only instantiated by the short-lived elevated worker."""
    def __init__(self):
        self.api = ctypes.WinDLL("kernel32", use_last_error=True)
        adv = ctypes.WinDLL("advapi32", use_last_error=True)
        token = ctypes.c_void_p()
        if not adv.OpenProcessToken(ctypes.c_void_p(-1), 0x28, ctypes.byref(token)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            privileges = (ctypes.c_uint32 * 4)(1, 0, 0, 2)
            if not adv.LookupPrivilegeValueW(None, "SeSystemEnvironmentPrivilege", ctypes.byref(privileges, 4)):
                raise ctypes.WinError(ctypes.get_last_error())
            ctypes.set_last_error(0)
            if not adv.AdjustTokenPrivileges(token, False, privileges, 0, None, None) or ctypes.get_last_error():
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            self.api.CloseHandle(token)

    def get(self, name):
        data = ctypes.create_string_buffer(65536)
        n = self.api.GetFirmwareEnvironmentVariableW(name, GLOBAL, data, len(data))
        if n:
            return data.raw[:n]
        if ctypes.get_last_error() != 203:  # ERROR_ENVVAR_NOT_FOUND
            raise ctypes.WinError(ctypes.get_last_error())
        return None

    def put(self, name, data):
        if not self.api.SetFirmwareEnvironmentVariableExW(name, GLOBAL, data, len(data or b""), 7 if data else 0):
            raise ctypes.WinError(ctypes.get_last_error())


def restart(fw, entry, reboot):
    order = fw.get("BootOrder")
    if (not order or len(order) % 2 or fw.get("BootNext") is not None
            or fw.get("SecureBoot") != b"\0"):
        raise ValueError("Boot policy")
    reserved = set(struct.unpack(f"<{len(order)//2}H", order))
    current = fw.get("BootCurrent")
    free = match = None
    for i in range(0xF400, 0xF410):
        if i in reserved or current == struct.pack("<H", i):
            continue
        data = fw.get(f"Boot{i:04X}")
        if data == entry:
            match = i
            break
        if data is None and free is None:
            free = i
    index = match or free
    if not index:
        raise ValueError("No unused slot")
    key, value = f"Boot{index:04X}", struct.pack("<H", index)
    created = selected = False
    try:
        if not match:
            if fw.get(key) is not None or fw.get("BootOrder") != order:
                raise ValueError("Slot changed")
            fw.put(key, entry)
            created = True
        if fw.get(key) != entry or fw.get("BootOrder") != order or fw.get("BootNext") is not None:
            raise ValueError("Firmware changed")
        fw.put("BootNext", value)
        selected = True
        if fw.get("BootNext") != value or fw.get(key) != entry or fw.get("BootOrder") != order:
            raise ValueError("Firmware verification")
        reboot()
    except Exception as error:
        try:
            if selected and fw.get("BootNext") == value:
                fw.put("BootNext", None)
                if fw.get("BootNext") == value:
                    raise RecoveryIncomplete("One-time boot selection remains active")
            if created and fw.get(key) == entry:
                if fw.get("BootNext") == value or fw.get("BootOrder") != order or fw.get("BootCurrent") == value:
                    raise RecoveryIncomplete("Firmware entry is still in use or boot order changed")
                fw.put(key, None)
                if fw.get(key) == entry:
                    raise RecoveryIncomplete("New firmware entry remains active")
        except OSError:
            raise RecoveryIncomplete("Could not verify firmware recovery") from error
        raise
