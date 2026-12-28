"""Correct the executable path in Arch's unmodified Deepin lock launcher."""
import gzip
import hashlib
import os
from pathlib import Path
import stat
import tempfile

LAUNCHER = "usr/bin/dde-lock"
FROM = b'REAL_BINARY="/usr/libexec/deepin/dde-lock"'
TO = b'REAL_BINARY="/usr/lib/deepin/dde-lock"'


def packaged(root, data):
    # A local administrator may have replaced the launcher. Only change the
    # version shipped by the installed package, including after an upgrade.
    entries = list((root / "var/lib/pacman/local").glob("deepin-session-shell-[0-9]*/mtree"))
    if len(entries) != 1:
        return False
    checksum = "sha256digest=" + hashlib.sha256(data).hexdigest()
    with gzip.open(entries[0], "rt", encoding="utf-8", errors="surrogateescape") as stream:
        for line in stream:
            if line.startswith("./" + LAUNCHER + " "):
                return checksum in line.split()
    return False


def repair(root):
    wrapper = root / LAUNCHER
    if not wrapper.is_file() or wrapper.is_symlink() or os.path.lexists(root / "usr/libexec/deepin/dde-lock"):
        return False
    info = wrapper.stat()
    if info.st_uid != os.geteuid() or info.st_size > 65536 or info.st_nlink != 1 or info.st_mode & 0o7022:
        return False
    data = wrapper.read_bytes()
    if data.count(FROM) != 1 or FROM not in data.splitlines() or not packaged(root, data):
        return False
    binary = root / "usr/lib/deepin/dde-lock"
    if not binary.is_file() or binary.is_symlink() or not binary.stat().st_mode & 0o111:
        raise OSError("Deepin lock executable is missing or not executable")
    with tempfile.NamedTemporaryFile(dir=wrapper.parent, delete=False) as out:
        temp = Path(out.name)
        try:
            out.write(data.replace(FROM, TO))
            out.flush()
            if os.geteuid() == 0:
                os.fchown(out.fileno(), info.st_uid, info.st_gid)
            os.fchmod(out.fileno(), stat.S_IMODE(info.st_mode))
            os.fsync(out.fileno())
            if not os.path.samestat(info, wrapper.lstat()) or wrapper.read_bytes() != data:
                raise OSError("Deepin lock launcher changed during installation")
            os.replace(temp, wrapper)
        finally:
            temp.unlink(missing_ok=True)
    return True


if __name__ == "__main__" and repair(Path("/")):
    print("Updated the Deepin lock launcher to use /usr/lib/deepin/dde-lock.")
