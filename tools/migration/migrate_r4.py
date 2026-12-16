#!/usr/bin/env python3
"""Install the seven FurrOS base packages shipped with the R4 offline image."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

SOURCE = "1.0-beta.4.3.2"
TARGET = SOURCE + ".1"
VERSION = "1.0.r202612150306-1"
TAG = f"v{TARGET}-r4"
ARCHIVE = "FurrOS-repository-4.3.2.1-rc4.tar.gz"
DIGEST = "510642ee9f6d86cd3696bc663570dd5df88dee41906590ec11845959b3ae3bcd"
BASE = ["furros-" + n for n in "academy branding drivers keyring mirrorlist staya wallpapers".split()]
KEY = "/usr/share/pacman/keyrings/furros.gpg"


def current():
    if Path("/run/archiso").exists() or Path("/var/lib/pacman/db.lck").exists():
        raise RuntimeError("Запустите из установленной системы при свободном pacman.")
    version = Path("/usr/share/furros/build-version").read_text().strip()
    release = Path("/etc/os-release").read_text().splitlines()
    if (version not in (SOURCE, TARGET) or "ID=furros" not in release
            or f'VERSION_ID="{version}"' not in release):
        raise RuntimeError("Нужна установленная FurrOS 4.3.2 с согласованной версией.")
    rows = subprocess.check_output(["pacman", "-Q", *BASE], text=True)
    packages = dict(row.split() for row in rows.splitlines())
    for name in BASE:
        if int(subprocess.check_output(["vercmp", packages[name], VERSION])) > 0:
            raise RuntimeError(f"{name} новее R4. Откат отменён.")
    return version, packages


def fetch(dest):
    mirrors = [f"https://furros.{zone}/downloads/releases" for zone in ("xyz", "ru", "online")]
    mirrors.append("https://github.com/FurrOS-linux/FurrOS/releases/download")
    for mirror in mirrors:
        result = subprocess.run(["curl", "-q", "--proto", "=https", "--proto-redir", "=https",
                                 "-fL", "--connect-timeout", "15", "--max-time", "1800",
                                 "--max-filesize", "580940316", "-o", str(dest),
                                 f"{mirror}/{TAG}/{ARCHIVE}"])
        if result.returncode == 0:
            with dest.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() == DIGEST:
                    return
            print(f"SHA-256 репозитория не совпадает на {mirror}.", file=sys.stderr)
        dest.unlink(missing_ok=True)
    raise RuntimeError("Не удалось скачать проверенный репозиторий R4.")


def verify(path):
    subprocess.run(["gpgv", "--keyring", KEY, str(path) + ".sig", str(path)], check=True)


def prepare(archive, folder):
    paths = [folder / f"{name}-{VERSION}-any.pkg.tar.zst" for name in BASE]
    wanted = {p.name for p in paths} | {p.name + ".sig" for p in paths}
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != DIGEST:
            raise RuntimeError("SHA-256 репозитория не совпадает.")
        stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r|gz") as tar:
            for member in tar:
                if member.name in wanted and member.isfile():
                    with (folder / member.name).open("xb") as out:
                        shutil.copyfileobj(tar.extractfile(member), out)
                    wanted.remove(member.name)
    if wanted:
        raise RuntimeError("В архиве отсутствуют пакеты или подписи.")
    for path in paths:
        verify(path)
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Только проверить систему и пакеты")
    args = parser.parse_args()
    if os.geteuid() != 0:
        raise RuntimeError("Запустите через sudo.")
    os.environ["PATH"] = "/usr/bin:/bin"
    before = current()
    expected = TARGET, dict.fromkeys(BASE, VERSION)
    if before == expected:
        print("Базовые пакеты R4 уже установлены.")
        return
    if shutil.disk_usage("/var/tmp").free < 2 * 1024**3:
        raise RuntimeError("Освободите 2 ГиБ в /var/tmp.")
    print("Обновление базовых пакетов R4. Перед подтверждением pacman сохраните резервную копию данных.")
    with tempfile.TemporaryDirectory(dir="/var/tmp") as tmp:
        folder = Path(tmp)
        archive = folder / ARCHIVE
        fetch(archive)
        paths = prepare(archive, folder)
        if current() != before:
            raise RuntimeError("Состояние системы изменилось. Повторите проверку.")
        if args.check:
            print("Версия, архив и подписи проверены. Установка не запускалась.")
            return
        subprocess.run(["pacman", "-U", "--needed", *paths], check=True)
        if current() != expected:
            raise RuntimeError("Проверьте версии пакетов и журнал /var/log/pacman.log.")
    print("Семь базовых пакетов обновлены до R4.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.CalledProcessError, tarfile.TarError) as error:
        sys.exit(f"Переход остановлен. {error}")
