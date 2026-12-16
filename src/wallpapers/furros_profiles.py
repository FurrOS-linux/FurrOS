import configparser
import os
import shlex
import shutil
import stat
import subprocess
import sys
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE if (HERE / "catalog.py").is_file() else HERE.parents[1] / "tools/furros_data"))
import catalog
from profile_config import awesome_config

PROFILES = tuple(desktop for desktop in catalog.DESKTOPS if desktop["session"])


def packages_for(desktop):
    # Keep the existing greeter. COSMIC's session itself depends on cosmic-greeter;
    # the package can coexist with the active display manager without enabling it.
    packages = [name for name in desktop["packages"] if name not in (desktop["dm"], "sddm-kcm")]
    if desktop["x11"]:
        packages.extend(catalog.X11_PACKAGES)
    if desktop["id"] == "kde":
        packages.extend(("qt6-multimedia", "qt6-multimedia-ffmpeg"))
    elif desktop["id"] in catalog.VIDEO_DESKTOPS:
        packages.append("mpv")
    return list(dict.fromkeys(packages))


def session_file(root, desktop):
    folder = "xsessions" if desktop["x11"] else "wayland-sessions"
    return root / "usr/share" / folder / (desktop["session"] + ".desktop")


def verify_session(root, desktop):
    session = session_file(root, desktop)
    entry = configparser.ConfigParser(interpolation=None)
    try:
        with session.open(encoding="utf-8") as file:
            entry.read_file(file)
        if entry.getboolean("Desktop Entry", "Hidden", fallback=False):
            raise ValueError("the session is hidden at sign-in")
        command = shlex.split(entry.get("Desktop Entry", "Exec"))
        if not command:
            raise ValueError("missing Exec command")
        launchers = command[:1]
        if try_exec := entry.get("Desktop Entry", "TryExec", fallback="").strip():
            launchers.append(try_exec)
        if desktop["id"] == "deepin":
            launchers.extend(("/usr/bin/dde-session", "/usr/bin/kwin_x11"))
        for launcher in dict.fromkeys(launchers):
            path = PurePosixPath(launcher)
            if path.is_absolute():
                candidates = [root.joinpath(*path.parts[1:])]
            elif len(path.parts) == 1:
                candidates = [root / folder / launcher for folder in ("usr/local/bin", "usr/bin")]
            else:
                candidates = []
            if not any(binary.is_file() and os.access(binary, os.X_OK) for binary in candidates):
                raise ValueError(f"session executable is unavailable: {launcher}")
    except (configparser.Error, ValueError) as error:
        raise ValueError(f"{session}: {error}") from error


def has_session(root, desktop):
    try:
        verify_session(root, desktop)
    except (OSError, ValueError):
        return False
    return True


def install_templates(root, config, desktop):
    required = catalog.TILING_CONFIGS.get(desktop["id"])
    if required is None:
        # Standard desktops load their FurrOS defaults in their own session.
        return []
    source = root / "usr/share/furros/skel" / desktop["id"] / ".config"
    for name in required:
        if not (source / name).is_file():
            raise ValueError(f"Missing desktop template: {source / name}")
    config.mkdir(parents=True, exist_ok=True)
    preserved = []
    files = [(path.relative_to(source), path) for path in sorted(source.rglob("*"))
             if not path.is_symlink() and path.is_file()]
    if desktop["id"] == "awesome":
        files.append((Path("awesome/rc.lua"), None))
    for relative, path in files:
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
            with file:
                if path is None:
                    stock = (root / "etc/xdg/awesome/rc.lua").read_text(encoding="utf-8")
                    file.write(awesome_config(stock).encode("utf-8"))
                    mode = 0o644
                else:
                    with path.open("rb") as original:
                        shutil.copyfileobj(original, file)
                    mode = 0o644 | (stat.S_IMODE(path.stat().st_mode) & 0o111)
            target.chmod(mode)
        except (OSError, ValueError):
            target.unlink(missing_ok=True)
            raise
    return preserved


def display_manager_config(root):
    path = root / "etc/systemd/system/display-manager.service"
    if path.is_symlink():
        return path.readlink()
    return path.read_bytes() if path.is_file() else None


def main(args):
    if os.geteuid() != 0 or len(args) != 1:
        return 2
    desktop = next((desktop for desktop in PROFILES if desktop["id"] == args[0]), None)
    if desktop is None:
        return 2
    root = Path("/")
    command = ["/usr/bin/pacman", "-Syu", "--needed", "--noconfirm", "--", *packages_for(desktop)]
    try:
        display_manager = display_manager_config(root)
        result = subprocess.run(command, check=False)
        if display_manager_config(root) != display_manager:
            raise ValueError("The display-manager.service configuration changed during the package transaction.")
        if result.returncode:
            return result.returncode
        verify_session(root, desktop)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
