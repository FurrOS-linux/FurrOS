import configparser
import os
import shlex
import shutil
import stat
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE if (HERE / "catalog.py").is_file() else HERE.parent / "installer"))
import catalog

PROFILES = tuple(desktop for desktop in catalog.DESKTOPS
                 if desktop["id"] in catalog.TILING_CONFIGS and desktop["id"] != "awesome")


def packages_for(desktop):
    packages = [name for name in desktop["packages"] if name != desktop["dm"]]
    if desktop["x11"]:
        packages.extend(catalog.X11_PACKAGES)
    return list(dict.fromkeys(packages))


def session_file(root, desktop):
    folder = "xsessions" if desktop["x11"] else "wayland-sessions"
    return root / "usr/share" / folder / (desktop["session"] + ".desktop")


def verify_session(root, desktop):
    session = session_file(root, desktop)
    entry = configparser.ConfigParser(interpolation=None)
    with session.open(encoding="utf-8") as file:
        entry.read_file(file)
    command = shlex.split(entry.get("Desktop Entry", "Exec"))
    launchers = command[:1]
    if try_exec := entry.get("Desktop Entry", "TryExec", fallback="").strip():
        launchers.append(try_exec)
    if not launchers or any(not shutil.which(launcher, path="/usr/local/bin:/usr/bin") for launcher in launchers):
        raise ValueError(f"{session}: missing session executable")


def install_templates(root, config, desktop):
    source = root / "usr/share/furros/skel" / desktop["id"] / ".config"
    for name in catalog.TILING_CONFIGS[desktop["id"]]:
        if not (source / name).is_file():
            raise ValueError(f"Missing desktop template: {source / name}")
    config.mkdir(parents=True, exist_ok=True)
    preserved = []
    for path in sorted(source.rglob("*")):
        if path.is_dir() or path.is_symlink() or not path.is_file():
            continue
        relative = path.relative_to(source)
        target = config / relative
        parents = [config.joinpath(*relative.parts[:depth]) for depth in range(1, len(relative.parts))]
        if any(parent.is_symlink() or (parent.exists() and not parent.is_dir()) for parent in parents):
            preserved.append(str(relative))
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        try:
            file = target.open("xb")
        except FileExistsError:
            preserved.append(str(relative))
            continue
        try:
            with file, path.open("rb") as original:
                shutil.copyfileobj(original, file)
            target.chmod(0o644 | (stat.S_IMODE(path.stat().st_mode) & 0o111))
        except OSError:
            target.unlink(missing_ok=True)
            raise
    return preserved


def main(args):
    if os.geteuid() != 0 or len(args) != 1:
        return 2
    desktop = next((desktop for desktop in PROFILES if desktop["id"] == args[0]), None)
    if desktop is None:
        return 2
    command = ["/usr/bin/pacman", "-Syu", "--needed", "--noconfirm", "--", *packages_for(desktop)]
    result = subprocess.run(command, check=False)
    if result.returncode:
        return result.returncode
    try:
        verify_session(Path("/"), desktop)
    except (OSError, configparser.Error, ValueError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
