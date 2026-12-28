#!/usr/bin/env python3
"""Upgrade a package-managed FurrOS Arch installation to the split 4.7 package set."""
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
from types import SimpleNamespace


HERE = Path(__file__).resolve().parent
TARGET = "1.0-beta.4.7"
LEGACY_SHA256 = "6b01a99124e4f13fdcc7a733e145407b589ab690cc6d7ba79fca24278a124dd8"
STATE = Path("/var/lib/furros-migration")
PENDING = STATE / "arch-47-running"
BOOT = Path("/proc/sys/kernel/random/boot_id")
GUARD = STATE / "arch-47-reboot"
UPDATER = Path("/usr/local/bin/furros-update")
PACMAN = "/usr/bin/pacman"
BEFORE = HERE / "channel_46.py"


def sibling(path):
    return SimpleNamespace(**runpy.run_path(str(path)))


old = sibling(BEFORE)
MODULE = HERE / "release_channel.py"
channel = sibling(MODULE if MODULE.is_file() else HERE.parents[1] / "src/update-center/release_channel.py")
guided = sibling(HERE / "migrate_all.py")
require = old.require
URLS = tuple(f"https://{host}/repo/{TARGET}/x86_64" for host in old.HOSTS) + (f"{old.RELEASES}/v{TARGET}",)
OWNERS = {
    UPDATER: "furros-update",
    old.BRAND: "furros-core",
    old.CENTER: "furros-control-center",
    Path("/usr/local/bin/furros-report"): "furros-report",
}


def route(text, interrupted, complete):
    fields = old.release(text)
    bases = fields.get("ID_LIKE", "").split()
    if "ubuntu" in bases or (bases and "arch" not in bases and fields.get("ID") != "arch"):
        raise ValueError("Этот выпуск предназначен только для FurrOS Arch.")
    if fields.get("ID") == "furros" and fields.get("VERSION_ID") == TARGET and "arch" in bases:
        return "current"
    stage = guided.stage(text, interrupted, complete, False)
    if stage in ("arch", "done"):
        return "arch"
    if stage in ("legacy", "r4") and not (interrupted and not complete) and old.early_native(fields):
        return "arch"
    require(stage == "legacy", "Не подтверждены владельцы системных файлов. Сначала проверьте pacman -Dk.")
    return "legacy"


def local_packages():
    return dict(line.split(" ", 1) for line in old.lines(PACMAN, "-Q")
                if line.startswith(("furros-", "nvidia-580xx-utils ")) and " " in line)


def verified_install(version, packages):
    require(old.ordinary(old.BRAND) and old.BRAND.read_text().strip() == version,
            "Версия в build-version не совпадает с os-release.")
    require(old.ordinary(old.ARCH_TRUST) and old.ARCH_TRUST.read_text().strip().upper() == f"{old.SIGNER}:4:"
            and old.ordinary(old.ARCH_KEY), "Проверьте установленный ключ репозитория FurrOS.")
    require(old.ordinary(UPDATER) and os.access(UPDATER, os.X_OK), "Нет штатного furros-update.")
    if version != TARGET:
        require(old.BASE_PACKAGES <= packages.keys() and old.lines(PACMAN, "-Qqo", str(UPDATER)) == ["furros-branding"],
                "Не удалось подтвердить пакеты исходной версии.")
        return
    for path, name in OWNERS.items():
        if name in {"furros-control-center", "furros-report"} and "furros-branding" not in packages:
            continue
        require(name in packages and old.ordinary(path) and old.lines(PACMAN, "-Qqo", str(path)) == [name],
                f"Проверьте файл {path} и пакет {name}.")
    if "furros-branding" in packages:
        require(channel.SPLIT_PACKAGES - {"furros-desktop"} <= packages.keys(),
                "Переход не завершён. Проверьте пакеты FurrOS и журнал pacman.")
    # A successful transaction does not imply a successful package scriptlet.
    # Check the effective trust database with the helper in the signed migrator.
    trust = subprocess.run(["/usr/bin/python3", "-I", str(HERE / "update_keys.py")])
    require(trust.returncode == 0,
            "Не удалось подтвердить ключи pacman. Выполните furros-update --verify-keys и проверьте журнал.")


def verify_target(url, work, packages):
    db = work / "furros.db"
    sig = work / "furros.db.sig"
    old.fetch(url + "/furros.db", db)
    old.fetch(url + "/furros.db.sig", sig)
    old.verify(old.ARCH_KEY, [sig, db])
    listing = subprocess.check_output(["/usr/bin/bsdtar", "-xOf", str(db), "*/desc"],
                                      text=True, timeout=15)
    index = channel.index_descriptions(listing)
    core = channel.require_split(index)
    for name in sorted(channel.SPLIT_PACKAGES.intersection(packages)):
        require(channel.compare_version("arch", index[name]["%VERSION%"], packages[name]) >= 0,
                f"Версия {name} на зеркале старее установленной.")
    filename = core["%FILENAME%"]
    package = work / filename
    signature = work / (filename + ".sig")
    old.fetch(url + "/" + filename, package, limit=32 * 1024 * 1024)
    require(hashlib.sha256(package.read_bytes()).hexdigest() == core["%SHA256SUM%"],
            "Хеш furros-core не совпал с подписанным индексом.")
    old.fetch(url + "/" + filename + ".sig", signature)
    old.verify(old.ARCH_KEY, [signature, package])
    require(old.lines("/usr/bin/bsdtar", "-xOf", str(package), "usr/share/furros/build-version") == [TARGET],
            "В подписанном пакете указана другая версия системы.")
    return hashlib.sha256(db.read_bytes()).hexdigest()


def sources():
    configured, before = channel.managed_arch()
    require(before and configured, "Проверьте подписи и источники [furros]. Пользовательские настройки сохранены.")
    require(not (old.SYNC.parent / "db.lck").exists(), "Завершите другую операцию pacman.")
    subprocess.run([PACMAN, "-Dk"], check=True, timeout=60)
    return configured, before


def choose(packages):
    errors = []
    for url in URLS:
        try:
            with tempfile.TemporaryDirectory(dir="/var/tmp") as tmp:
                digest = verify_target(url, Path(tmp), packages)
                print("Подтверждена подпись 4.7 ·", url, digest, flush=True)
                return url
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
            errors.append(f"{url} — {error}")
    raise RuntimeError("Нет проверенного источника 4.7.\n" + "\n".join(errors))


def connect(before, first):
    after = channel.source_data("arch", [first, *(url for url in URLS if url != first)])
    if before == after:
        old.expire()
        return after
    backup = old.ARCH_LIST.with_name(old.ARCH_LIST.name + ".before-47")
    saved = old.existing(backup)
    if saved is None:
        old.atomic(backup, None, before[old.ARCH_LIST])
    else:
        require(saved == before[old.ARCH_LIST] or set(before[old.ARCH_LIST].splitlines())
                == set(after[old.ARCH_LIST].splitlines()), f"Проверьте предыдущую копию {backup}.")
    channel.activate(before, after)
    return after


def update(before, version, packages, first):
    import fcntl
    journal = HERE / "update_journal.py"
    subprocess.run(["/usr/bin/python3", "-I", str(journal), "init"], check=True)
    fd = os.open("/run/furros-update", os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError("Уже идёт системное обновление. Дождитесь его завершения.") from None
        apply_locked(before, version, packages, first, fd)
    finally:
        os.close(fd)


def run_updater(fd):
    env = dict(os.environ, FURROS_KEEP_UPDATE_CHANNEL="1", FURROS_UPDATE_FD=str(fd))
    env["LANG"] = env.get("LANG") or "C.UTF-8"
    subprocess.run(["/usr/bin/bash", str(HERE / "furros-update")], cwd="/", env=env,
                   pass_fds=(fd,), check=True)


def apply_locked(before, version, packages, first, fd):
    require(sources()[1] == before and old.installed("arch") == version and local_packages() == packages,
            "Система изменилась во время проверки. Повторите запуск.")
    baseline = old.package_state("arch")
    STATE.mkdir(mode=0o700, exist_ok=True)
    require(not PENDING.is_symlink(), "Проверьте состояние перехода.")
    PENDING.touch(mode=0o600)
    after = connect(before, first)
    try:
        require(channel.managed_arch()[1] == after, "pacman не подхватил список зеркал.")
        run_updater(fd)
        require(old.release(old.OS_RELEASE.read_text()).get("VERSION_ID") == TARGET, "Переход ещё не завершён.")
        verified_install(TARGET, local_packages())
        sources()
    except BaseException:
        if baseline and old.package_state("arch") == baseline and old.installed("arch") == version:
            if after != before:
                channel.activate(after, before)
            PENDING.unlink()
            print("Прежние источники сохранены.", file=sys.stderr)
        else:
            print("Пакеты изменились. Проверьте furros-update --status и повторите команду.", file=sys.stderr)
        raise
    PENDING.unlink()
    print("Установлена FurrOS 4.7. Перезагрузитесь. Следующие обновления — furros-update.")
    print("После перезагрузки проверьте ключи и загрузку командами "
          "furros-update --verify-keys и furros-update --verify-boot.")


def migrate(check):
    complete = guided.JOURNAL / "guided-complete"
    previous = STATE / "4.2" / "legacy-boot"
    require(not previous.is_symlink() and (not previous.exists() or previous.read_text().strip() == "complete"),
            "Сначала завершите начатый переход загрузчика 4.2.")
    text = old.OS_RELEASE.read_text()
    action = route(text, guided.JOURNAL.exists(), old.ordinary(complete) and complete.read_text().strip() == "4.3")
    boot_id = BOOT.read_text().strip()
    require(boot_id and not any(g.is_symlink() or g.is_file() and g.read_text().strip() == boot_id
                                for g in (GUARD, guided.GUARD, guided.PREVIOUS_GUARD)),
            "Сначала перезагрузитесь, затем повторите ту же команду.")
    if action == "legacy":
        script = HERE / "legacy.sh"
        require(hashlib.sha256(script.read_bytes()).hexdigest() == LEGACY_SHA256, "Неверная сумма компонента перехода.")
        print("Подготовка загрузчика старой системы для перехода на 4.7.", flush=True)
        guided.execute(["/usr/bin/bash", str(script)] + (["--check"] if check else []), "legacy", "4.3")
        if not check:
            STATE.mkdir(mode=0o700, exist_ok=True)
            old.atomic(GUARD, old.existing(GUARD), (boot_id + "\n").encode())
            print("Перезагрузитесь и повторите эту команду. Если нужен штатный Linux, выберите Other kernels → Standard kernel (linux).")
        return
    version = old.release(text)["VERSION_ID"]
    packages = local_packages()
    verified_install(version, packages)
    if action == "current":
        if PENDING.exists():
            require(not PENDING.is_symlink(), "Проверьте состояние перехода.")
            print("Осталась проверка предыдущего перехода. Выполните furros-update --status.")
            if not check:
                subprocess.run([str(UPDATER)], check=True)
                verified_install(TARGET, local_packages())
                PENDING.unlink()
        else:
            print("Установлена FurrOS 4.7. Используйте furros-update.")
        return
    _, before = sources()
    first = choose(packages)
    if "nvidia-580xx-utils" in packages:
        print("Обнаружена NVIDIA 580xx. Совместимость с Xorg будет проверена перед заменой пакетов.")
    if check:
        print("Проверка завершена. Пакеты и список зеркал не изменены.")
        return
    require(input("Сохраните важные файлы. Для перехода на 4.7 введите 4.7: ").strip() == "4.7", "Отменено.")
    update(before, version, packages, first)


def main(args):
    require(args in ([], ["--check"]), "Допустим только параметр --check.")
    require("systemd.volatile=overlay" not in Path("/proc/cmdline").read_text().split(),
            "Временный снимок. Сохраните файлы отдельно и выберите обычный пункт FurrOS в меню загрузки.")
    require(os.geteuid() == 0 and os.uname().machine == "x86_64" and not STATE.is_symlink()
            and not Path("/run/archiso").exists() and not Path("/usr/share/furros/ubuntu-live").exists(),
            "Запустите через sudo в установленной FurrOS Arch x86_64.")
    import fcntl
    with open("/run/furros-migration.lock", "a", opener=lambda path, flags:
              os.open(path, flags | os.O_NOFOLLOW, 0o600)) as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError("Другой экземпляр мигратора уже запущен.") from None
        migrate("--check" in args)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, RuntimeError, EOFError, subprocess.SubprocessError) as error:
        sys.exit(f"Переход на 4.7 остановлен. {error}")
