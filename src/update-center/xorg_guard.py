"""Check Xorg's video ABI before a managed Arch transaction changes the display stack."""
from pathlib import Path
import os
import re
import subprocess
import sys

SERVER = "xorg-server"
DRIVER = "nvidia-580xx-utils"
HOOK = "03-furros-xorg.hook"


def query(*args):
    return subprocess.run(
        ["/usr/bin/pacman", *args], env=dict(os.environ, LC_ALL="C"),
        stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True, timeout=30,
    ).stdout


def package(name, installing):
    # PreTransaction runs under pacman's lock, after sync. Only read the databases.
    if installing:
        rows = query("-Sp", "--print-format", "%n %v %P", "--noconfirm", name)
        for row in rows.splitlines():
            if row.startswith(name + " "):
                return row.split()[1], row
    else:
        info = query("-Qi", name)
        match = re.search(r"^Version\s*:\s*(\S+)", info, re.M)
        if match:
            return match[1], info
    raise ValueError(f"Cannot determine the selected version of {name}.")


def abi(info):
    match = re.search(r"\bX-ABI-VIDEODRV_VERSION=(\d+)(?:\.\d+)?\b", info)
    if not match:
        raise ValueError("Missing Xorg video driver ABI.")
    return int(match[1])


def affected(version, major):
    match = re.fullmatch(r"(?:\d+:)?580\.(\d+)(?:\.(\d+))?-[\d.]+", version)
    if not match:
        raise ValueError("Cannot determine NVIDIA 580xx package version.")
    return major >= 28 and (int(match[1]), int(match[2] or 0)) <= (196, 11)


def check(changes):
    changes = set(changes) & {DRIVER, SERVER}
    if not changes:
        return
    installed = set(query("-Qq").splitlines())
    if not {DRIVER, SERVER} <= installed | changes:
        return
    driver = package(DRIVER, DRIVER in changes)[0]
    server, metadata = package(SERVER, SERVER in changes)
    major = abi(metadata)
    if not affected(driver, major):
        return
    message = (f"Xorg {server} (video ABI {major}) is incompatible with NVIDIA {driver}. "
               "The X11 login screen may fail. Check furros-drivers --display-report.")
    # An existing mismatch on a Wayland system must not lock out unrelated upgrades.
    if {DRIVER, SERVER} <= installed and affected(package(DRIVER, False)[0], abi(package(SERVER, False)[1])):
        print(message, file=sys.stderr)
        return
    raise ValueError(message + " Upgrade stopped before replacing packages. Use a compatible driver and Xorg together.")


def hook_dirs():
    # An explicit --hookdir replaces pacman's implicit default. Non-default HookDir
    # entries in pacman.conf are still processed by pacman in their configured order.
    here = Path(__file__).resolve().parent
    if not (here / HOOK).is_file():
        raise ValueError("Missing FurrOS Xorg transaction hook.")
    paths = subprocess.run(["/usr/bin/pacman-conf", "HookDir"], text=True,
                           capture_output=True, check=True, timeout=10).stdout.splitlines()
    if [p.rstrip("/") for p in paths] == ["/etc/pacman.d/hooks"]:
        print("--hookdir=/etc/pacman.d/hooks")
    print(f"--hookdir={here}")


def main(args):
    if args == ["--hook-dirs"]:
        hook_dirs()
    elif args == ["--check-x11"]:
        # A session can be broken even when --needed would skip every package.
        if {DRIVER, SERVER} <= set(query("-Qq").splitlines()):
            driver = package(DRIVER, False)[0]
            server, info = package(SERVER, False)
            if affected(driver, abi(info)):
                hint = "Check furros-drivers --display-report before starting X11."
                if server == "26.1.0-4" and driver == "580.196.11-1":
                    hint += " To check recovery options run furros-drivers --repair-x11 --check."
                raise ValueError(f"Xorg {server} is incompatible with NVIDIA {driver}. {hint}")
    elif args == ["--transaction"]:
        check(sys.stdin.read().splitlines())
    elif args == ["--aur"]:
        # An AUR helper builds outside this transaction. It cannot provide an
        # authenticated version to the hook before its separate system upgrade.
        if SERVER in query("-Qq").splitlines() and any(
                abi(package(SERVER, sync)[1]) >= 28 for sync in (False, True)):
            raise ValueError("Check NVIDIA 580xx compatibility with Xorg ABI 28 before installing from the AUR.")
    else:
        raise ValueError("Expected --transaction, --check-x11, --aur or --hook-dirs.")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"FurrOS Xorg: {error}")
