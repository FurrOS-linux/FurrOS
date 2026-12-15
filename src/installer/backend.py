#!/usr/bin/env python3
"""FurrOS installer backend. Runs as root, reads a JSON plan, installs the system.

Protocol on stdout (one per line):
    @@P <percent> <text>     progress
    @@S <step-id>            a named step started (for the checklist in the GUI)
    @@E <text>               fatal error (process exits non-zero)
    anything else            log output
"""
import configparser
import fcntl
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import threading
import time
import tempfile
import tomllib
from contextlib import contextmanager, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "drivers"))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "wallpapers"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import catalog  # noqa: E402
import planner  # noqa: E402
import furros_hw  # noqa: E402
from furros_wallpaper_assets import fetch_video, load_video_manifest  # noqa: E402
from repo_urls import mirrorlist_text, read_mirrorlist  # noqa: E402
from i18n import STRINGS  # noqa: E402
from mirrors import deprioritize_mirrors, prioritize_mirrorlist, unavailable_packages  # noqa: E402
from nvidia_repo import DRIVER_PACKAGES, NvidiaRepoError, driver_repository  # noqa: E402
from repository_signatures import RepositoryVerifier  # noqa: E402
from package_progress import PackageProgress  # noqa: E402
from profile_config import terminal_settings, awesome_config  # noqa: E402

MNT = Path("/mnt/furros")
SHARE = Path("/usr/share/furros")
MIRRORLIST = Path("/etc/pacman.d/mirrorlist")
PACMAN_SYNC = Path("/var/lib/pacman/sync")
OFFLINE_REPO = SHARE / "offline-packages"
PACKAGE_CACHE = Path("/tmp/furros-package-cache")
DOWNLOAD_ATTEMPTS = 3
MIRROR_DOWNLOAD_ERROR = re.compile(r"^error: failed retrieving file '.+' from (\S+?)\s*:\s+")
DRY = False
INTERACTIVE = False
LANG = "ru"


_out_lock = threading.Lock()


def out(line):
    with _out_lock:  # Package progress is also reported from the cache sampler thread.
        print(line, flush=True)


def T(key, *args):
    """Translate a backend message into the UI language chosen in the installer."""
    text = key if LANG == "ru" else STRINGS.get(key, {}).get(LANG, key)
    return text.format(*args) if args else text


def progress(pct, key, *args):
    out(f"@@P {pct:.1f} {T(key, *args)}")


def step(sid):
    out(f"@@S {sid}")


def warn(message, *args):
    out(f"@@W {T(message, *args)}")


class InstallError(Exception):
    pass


class StalePackagesError(InstallError):
    pass


def offer_skip(component, error):
    out(f"! {component}: {error}")
    if INTERACTIVE:
        out("@@C " + json.dumps({"title": component, "detail": str(error)}, ensure_ascii=False))
        if sys.stdin.readline().strip() != "skip":
            raise InstallError(T("Установка прервана после ошибки: {0} · {1}", component, error))
    warn("Пропущено: {0} · {1}", component, error)


def run(cmd, *, input=None, check=True, chroot=False, stream=None, env=None, detail=False, quiet=False):
    """Run a command, echoing its output to the log. `stream` gets each line."""
    if isinstance(cmd, str):
        cmd = ["bash", "-c", cmd]
    if chroot:
        cmd = ["arch-chroot", str(MNT)] + cmd
    shown = " ".join(shlex.quote(c) for c in cmd)
    if "useradd" in cmd:
        shown = "useradd …"
    out(f"$ {shown}")
    if DRY:
        time.sleep(0.15)
        return ""
    with subprocess.Popen(cmd, stdin=subprocess.PIPE if input is not None else subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1,
                          env={**os.environ, **(env or {})}) as p:
        if input is not None:
            p.stdin.write(input)
            p.stdin.close()
        buf = []
        for line in p.stdout:
            line = line.rstrip("\n")
            buf.append(line)
            if not quiet:
                out("  " + line if line.startswith("@@") else line)
            if stream:
                stream(line)
    if quiet and p.returncode != 0:
        for line in buf:
            out("  " + line if line.startswith("@@") else line)
    if check and p.returncode != 0:
        if detail:
            lines = [line.strip() for line in buf if line.strip()]
            errors = [line for line in lines if line.lower().startswith(("error:", "==> error:"))]
            details = list(dict.fromkeys([*errors[-6:], *lines[-6:]]))
            if details:
                raise InstallError(" · ".join(details))
        raise InstallError(T("Команда завершилась с ошибкой ({0}): {1}", p.returncode, shown))
    return "\n".join(buf)


def run_package_download(cmd, percent, *, chroot=False, stream=None):
    """Retry an aborted download before pacman starts changing installed packages."""
    mirrorlist = MNT / MIRRORLIST.relative_to("/") if chroot else MIRRORLIST
    for attempt in range(1, DOWNLOAD_ATTEMPTS + 1):
        failed_hosts = set()
        download_failed = False
        modifying_packages = False
        missing_archive = False

        def on_line(line):
            nonlocal download_failed, modifying_packages, missing_archive
            if match := MIRROR_DOWNLOAD_ERROR.match(line):
                failed_hosts.add(match[1].lower())
                missing_archive |= ".pkg.tar." in line and "returned error: 404" in line
            if line.startswith(("error:", "warning:")) and "failed to retrieve some files" in line:
                download_failed = True
            if failed_hosts and line.startswith("error: failed to synchronize all databases"):
                download_failed = True
            if line.startswith(":: Processing package changes"):
                modifying_packages = True
            if stream:
                stream(line)

        try:
            return run(cmd, chroot=chroot, stream=on_line, env={"LC_ALL": "C"}, detail=True)
        except InstallError as error:
            if not download_failed or modifying_packages:
                raise
            if attempt == DOWNLOAD_ATTEMPTS:
                if missing_archive:
                    raise StalePackagesError(str(error)) from error
                raise
            deprioritize_mirrors(mirrorlist, failed_hosts)
            progress(percent, "Повторяю скачивание пакетов ({0}/{1})", attempt + 1, DOWNLOAD_ATTEMPTS)
            time.sleep(attempt * 2)


def write(path, text, mode=None):
    path = Path(str(MNT) + str(path)) if str(path).startswith("/") else Path(path)
    out(f"# write {path}")
    if DRY:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    if mode is not None:
        path.chmod(mode)


def part(disk, n):
    return f"{disk}p{n}" if re.search(r"\d$", disk) else f"{disk}{n}"


def is_uefi():
    return Path("/sys/firmware/efi").exists()


def windows_installation_source():
    try:
        return planner.call("--keep-windows", {})
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error


def verify_windows_installation_source(plan):
    protected = plan.get("_keep_windows")
    if protected and windows_installation_source() != protected:
        raise InstallError("The protected Windows ISO partition changed. Restart the installer.")


def validate_plan(plan):
    if not isinstance(plan, dict) or any(k.startswith("_") for k in plan):
        raise InstallError("Invalid installation plan")
    try:
        protected = None if DRY else windows_installation_source()
        if protected:
            checked = planner.validate(plan, is_uefi(), protected)
        else:
            checked = planner.validate(plan, DRY or is_uefi())
        if "username" not in plan:
            raise InstallError("Missing username")
        planner.account(plan)
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error
    if sorted(checked["targets"]) != sorted(installation_devices(plan)):
        raise InstallError("Installation device selection changed")
    mode = plan["mode"]
    if mode == "manual" and plan.get("encrypt"):
        validate_manual_luks_selection(plan)
    if plan.get("encrypt"):
        passphrase = plan.get("encrypt_password")
        if not isinstance(passphrase, str) or len(passphrase) < 6 or not all(" " <= c <= "~" for c in passphrase):
            raise InstallError(T("Пароль шифрования должен содержать не менее шести символов из раскладки США."))
    password = plan.get("password", "")
    if not isinstance(password, str) or len(password) < catalog.MIN_PASSWORD_LENGTH or any(c in password for c in "\r\n\0"):
        raise InstallError(f"Password must have at least {catalog.MIN_PASSWORD_LENGTH} characters and no line breaks or NUL")
    plan["kernel"] = checked["kernel"]
    if plan.get("layout_toggle", "grp:alt_shift_toggle") not in dict(catalog.LAYOUT_TOGGLES):
        raise InstallError("Invalid keyboard layout shortcut")
    for key in ("wallpaper", "wallpaper_video", "locale"):
        if plan.get(key) and (not isinstance(plan[key], str) or not re.fullmatch(r"[a-zA-Z0-9_.@-]+", plan[key])):
            raise InstallError(f"Invalid installation option: {key}")
    if "hostname" in plan and (not isinstance(plan["hostname"], str) or not re.fullmatch(
            r"[A-Za-z0-9][A-Za-z0-9-]{0,62}", plan["hostname"])):
        raise InstallError("Invalid hostname")
    if "timezone" in plan:
        timezone = plan["timezone"]
        if not isinstance(timezone, str) or not re.fullmatch(r"[a-zA-Z0-9_+-]+(?:/[a-zA-Z0-9_+-]+)*", timezone) or (not DRY and not (
                Path("/usr/share/zoneinfo") / timezone.lstrip("/")).is_file()):
            raise InstallError("Invalid time zone")
    if mode != "manual" and not DRY:
        disk = device_info(plan["disk"])
        if disk["type"] != "disk" or disk.get("ro") in (True, "1") or is_live_medium(plan["disk"]):
            raise InstallError("Installation requires a disk other than the live medium")
        if mode == "whole" and int(disk["size"]) < catalog.FURROS_MIN:
            raise InstallError(T("Слишком маленький: нужно хотя бы 20 ГиБ"))
    if protected:
        plan["_keep_windows"] = protected


def device_info(device):
    try:
        return planner.call("--device-info", device)
    except planner.PlanningError as error:
        raise InstallError(f"Cannot inspect {device}: {error}") from error


def installation_devices(plan):
    mode = plan["mode"]
    if mode == "manual":
        yield plan.get("root_part", "")
        yield plan.get("esp", "")
        if plan.get("encrypt"):
            yield plan.get("boot_part", "")
        return
    yield plan.get("disk", "")
    if mode == "alongside":
        yield plan.get("esp", "")
        if plan.get("shrink"):
            yield plan["shrink"].get("part", "")


def installation_device_identity(device):
    try:
        # Linux assigns a new sequence even when a replacement reuses the device path.
        sequence = run(["blockdev", "--getdiskseq", device], quiet=True).strip()
        info = device_info(device)
        return int(sequence), info["maj:min"], info["partuuid"], info["size"], info["type"]
    except (InstallError, OSError, subprocess.SubprocessError, ValueError, LookupError) as error:
        raise changed_installation_device(device) from error


def changed_installation_device(device):
    return InstallError(T("Устройство {0} изменилось или отключилось после проверки. Выбери диск заново.", device))


def capture_installation_devices(plan):
    if not DRY:
        plan["_target_identities"] = {device: installation_device_identity(device)
                                      for device in installation_devices(plan)}
        if "confirmed_devices" in plan:
            expected = plan["confirmed_devices"]
            if not isinstance(expected, dict) or set(expected) != set(plan["_target_identities"]):
                raise InstallError("Device confirmation is incomplete")
            for path, (seq, _, uuid, size, _) in plan["_target_identities"].items():
                if expected[path] != [str(seq), uuid, size]:
                    raise changed_installation_device(path)


def verify_installation_devices(plan):
    if not DRY:
        for device, identity in plan["_target_identities"].items():
            if installation_device_identity(device) != identity:
                raise changed_installation_device(device)


def require_unused_device(device):
    if DRY:
        return
    mounts = run(["lsblk", "--list", "--noheadings", "--output", "MOUNTPOINTS", "--", device], detail=True)
    if mounts.strip():
        raise InstallError(T("Устройство {0} всё ещё смонтировано или используется для подкачки. "
                             "Закрой программы и окна, открытые на этом устройстве.", device))


def unmount_installation():
    run(["gpgconf", "--homedir", str(MNT / "etc/pacman.d/gnupg"), "--kill", "all"], check=False)
    try:
        run(["umount", "-R", str(MNT)], detail=True)
    except InstallError:
        time.sleep(1)
        run(["umount", "-R", str(MNT)], detail=True)


@contextmanager
def installation_lock():
    if DRY:
        yield
        return
    descriptor = os.open("/run/furros-install.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise InstallError("Установка FurrOS уже запущена в другом процессе.") from error
        yield
    finally:
        os.close(descriptor)


def release_installation_resources(plan):
    """Release only mounts and encryption opened by this installation."""
    target = plan["_mounted_target"]
    if target and os.path.ismount(MNT):
        source = run(["findmnt", "-nro", "SOURCE", "--mountpoint", str(MNT)]).split("[", 1)[0].strip()
        if not source or os.path.realpath(source) != os.path.realpath(target):
            raise InstallError(f"Mount source at {MNT} changed: {source}")
        unmount_installation()
    plan["_mounted_target"] = None
    if plan["_crypt_open"]:
        run(["cryptsetup", "close", "cryptroot"], detail=True)
        plan["_crypt_open"] = False


# ------------------------------------------------------------------ steps
def prepare(plan):
    step("prepare")
    if plan.get("offline"):
        if not DRY and not all((OFFLINE_REPO / f"{repo}.db").is_file() for repo in ("core", "extra")):
            raise InstallError(T("В этом образе нет пакетов для установки без интернета."))
        prepare_keyring()
        return
    progress(1, "Проверяю интернет и часы")
    run("timedatectl set-ntp true", check=False)
    if not DRY:
        mirrors = prioritize_mirrorlist(
            MIRRORLIST, lambda checked, total: progress(2, "Проверяю зеркала: {0}/{1}", checked, total),
        )
        if mirrors:
            progress(2, "Ответило зеркал: {0}. Быстрые поставлены первыми", mirrors)
        else:
            raise InstallError(T("Нет доступа к зеркалам Arch Linux. Подключись к Wi-Fi или по кабелю и повтори проверку."))
    prepare_keyring()
    run("sed -i 's/^#\\?ParallelDownloads.*/ParallelDownloads = 2/' /etc/pacman.conf")
    # Keep pacman's idle timeout and its built-in mirror fallback.
    run("sed -i '/^DisableDownloadTimeout/d' /etc/pacman.conf")
    if wants_multilib(plan):
        run(r"sed -i '/^#\[multilib\]/,+1 s/^#//' /etc/pacman.conf")
    # Verify a signed package even when archlinux-keyring is already up to date.
    progress(3, "Загружаю обновления ключей Arch Linux")
    run_package_download(["pacman", "-Sy", "--noconfirm", "archlinux-keyring"], 3)


def prepare_keyring():
    progress(3, "Проверяю ключи Arch Linux")
    # Archiso owns the live keyring. Join its oneshot instead of running a second
    # pacman-key concurrently, including when installing from local packages.
    unit = "pacman-init.service"
    try:
        run(["timeout", "15s", "systemctl", "--no-block", "start", unit], detail=True)
        if DRY:
            return
        start = time.monotonic()
        while True:
            state = run(["timeout", "10s", "systemctl", "show", "-p", "ActiveState",
                         "--value", unit], detail=True, quiet=True).strip()
            if state == "active":
                return
            elapsed = int(time.monotonic() - start)
            if state == "failed" or elapsed >= 240:
                raise InstallError(f"{unit}: {state} ({elapsed}s)")
            progress(3, "Подготовка ключей Arch Linux · {0} с", elapsed)
            time.sleep(3)
    except InstallError as error:
        run(["timeout", "10s", "journalctl", "--no-pager", "-b", "-u", unit, "-n", "25"], check=False)
        raise InstallError(T("Не удалось подготовить ключи Arch Linux. Проверь дату и время. Подробности в журнале: {0}", error)) from error


def release_previous_installation(_plan):
    if not DRY and os.path.ismount(MNT):
        source = run(["findmnt", "-nro", "SOURCE", "--mountpoint", str(MNT)]).split("[", 1)[0].strip()
        unmount_installation()
        if source == "/dev/mapper/cryptroot":
            run(["cryptsetup", "close", "cryptroot"], detail=True)


def largest_free(disk):
    """(first sector, last sector, sector size) of the biggest unallocated region, aligned to 1 MiB."""
    result = planner.call("--free-space", disk)
    first, last = result["range"] or (0, -1)
    return first, last, result["unit"]


def boot_in_root(plan):
    """/boot (kernel + initramfs) inside the Btrfs root, so every snapshot carries the kernel its modules belong to.
    On a separate /boot grub-btrfs boots every snapshot with today's kernel: after a kernel update an older
    snapshot then has no matching /usr/lib/modules (no graphics, no network). Encrypted roots keep a plain /boot:
    GRUB can't open LUKS2 with argon2."""
    if plan.get("mode") == "manual":
        return not plan.get("encrypt")
    return plan.get("filesystem") == "btrfs" and not plan.get("encrypt")


def shared_esp(plan):
    """An EFI partition FurrOS didn't create and only adds its loader to: next to Windows, or the person's own
    partitions (another Linux, e.g. Arch, already lives there)."""
    return plan.get("mode") in ("alongside", "manual")


def check_windows_shut_down(disk, *, skip=None):
    """Refuse to go next to a Windows that is hibernated or has Fast Startup on: it is not really off, and writing
    to the shared EFI partition (or Windows waking up over our changes) can damage it. Nothing is touched yet."""
    if DRY:
        return
    out_ = run(["lsblk", "-lnpo", "PATH,FSTYPE", disk], detail=True, quiet=True)
    for line in out_.splitlines():
        f = line.split()
        if f and f[0] == skip:
            continue
        if len(f) == 2 and f[1] == "ntfs":
            # ntfs-3g.probe exit codes: 14 = hibernated (Fast Startup or hibernation), 15 = not cleanly unmounted
            if not shutil.which("ntfs-3g.probe"):
                raise InstallError("Cannot verify Windows state without ntfs-3g.probe")
            rc = subprocess.run(["ntfs-3g.probe", "--readwrite", f[0]], capture_output=True).returncode
            out(f"ntfs-3g.probe {f[0]}: {rc}")
            if rc in (14, 15):
                raise InstallError(T("Windows не выключена до конца (включён «Быстрый запуск» или гибернация). "
                                     "Загрузи Windows, выполни в командной строке от администратора powercfg /h off, "
                                     "выключи компьютер через «Завершение работы» и запусти установку снова. "
                                     "Диск не тронут"))
            if rc != 0:
                raise InstallError(f"Cannot verify NTFS state on {f[0]} (ntfs-3g.probe: {rc})")
        elif len(f) == 2 and f[1] == "BitLocker":
            # an encrypted volume can't be probed: the window's help text asks for powercfg /h off instead
            out(f"{f[0]}: BitLocker, Fast Startup can't be checked from here")


ESP_GUID = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
MSR_GUID = "e3c9e316-0b5c-4db8-817d-f92df00215ae"  # Microsoft reserved: Windows Setup makes one on every GPT disk


def windows_on_any_disk():
    """An installed Windows on any disk: its reserved partition, or a BitLocker volume. A plain NTFS partition alone
    doesn't count, that may just be a USB stick or a data disk."""
    if DRY:
        return False
    lines = subprocess.run(["lsblk", "-lnpo", "PARTTYPE,FSTYPE"], capture_output=True, text=True).stdout.splitlines()
    return any(MSR_GUID in line.lower() or "BitLocker" in line for line in lines)
ESP_MIN_FREE = 4 * 1024 ** 2  # GRUB's grubx64.efi is ~200 KiB; Windows Setup makes the ESP only 100 MiB


def check_shared_esp(disk, esp):
    """Before touching anything: the disk is GPT (sgdisk would silently turn an MBR disk into GPT and break a BIOS
    Windows), the ESP really is this disk's EFI partition, and it has room for GRUB's loader."""
    if DRY:
        return
    info = subprocess.run(["lsblk", "-ndo", "PTTYPE", disk], capture_output=True, text=True).stdout.strip()
    part_ = subprocess.run(["lsblk", "-ndo", "PKNAME,PARTTYPE,FSTYPE", esp], capture_output=True, text=True).stdout.split()
    out(f"disk {disk}: {info}; esp {esp}: {' '.join(part_)}")
    if info != "gpt" or len(part_) < 3 or f"/dev/{part_[0]}" != disk or part_[1].lower() != ESP_GUID or part_[2] != "vfat":
        raise InstallError(T("На этом диске нет раздела EFI (диск не GPT): поставь FurrOS на весь диск или на другой"))
    # read-only look: Windows' EFI partition is not written until grub-install
    tmp = "/run/furros-esp-check"
    run(f"mkdir -p {tmp} && mount -o ro -t vfat {esp} {tmp}")
    try:
        st = os.statvfs(tmp)
        free = st.f_bavail * st.f_frsize
    finally:
        run(f"umount {tmp}", check=False)
    out(f"esp free: {free // 1024} KiB")
    if free < ESP_MIN_FREE:
        raise InstallError(T("В разделе EFI меньше {0} МБ свободного места, загрузчик FurrOS туда не поместится. Диск не тронут",
                             ESP_MIN_FREE // 1024 ** 2))


FURROS_MIN = catalog.FURROS_MIN
WIN_RESERVE = 10 * 1024 ** 3  # left free inside Windows after shrinking
MIB = 1024 ** 2


def disk_layout(disk):
    """sfdisk's view of the disk: {"sectorsize": n, "partitions": [{"node", "start", "size", "type", "uuid", ...}]}."""
    return json.loads(subprocess.run(["sfdisk", "-J", disk], capture_output=True, text=True, check=True).stdout)["partitiontable"]


def ntfs_min_bytes(text):
    """ntfsresize --info-mb-only prints "Minsize (in MB): 2105" (nothing when it can't shrink). Its MB are 10^6;
    counted here as MiB, which leaves Windows a little more room."""
    m = re.search(r"Minsize[^:]*:\s*(\d+)", text or "")
    return int(m.group(1)) * 1024 ** 2 if m else 0


def check_shrink_gap(start, current_bytes, new_bytes, sector_size):
    """Count only space guaranteed to be released, even on an unaligned partition."""
    if sector_size not in (512, 1024, 2048, 4096) or start < 0 or not 0 < new_bytes < current_bytes:
        raise InstallError("Invalid NTFS partition geometry")
    first = start + new_bytes // sector_size
    last = start + current_bytes // sector_size - 1
    first, last = planner.largest_gap([(first, last)], sector_size)
    if (last - first + 1) * sector_size < FURROS_MIN:
        raise InstallError(T("На диске меньше 20 ГиБ свободного места: освободи место в Windows («Сжать том»)"))


def shrink_windows(disk, shrink):
    """Make room next to Windows by shrinking its NTFS partition at the end (its start never moves).
    ntfsresize(8): it never touches the partition table, so the filesystem is shrunk first and then the partition,
    never smaller than the new filesystem ("otherwise you won't be able to boot"). sfdisk -N changes only the size:
    "the unspecified fields of the partition are not modified", so the type, unique GUID (which Windows' boot
    manager uses to find its partition) and name stay. Every check that can fail runs before the first write."""
    p, give = shrink["part"], int(shrink["bytes"])
    name = os.path.basename(p)
    pk, fstype = (subprocess.run(["lsblk", "-ndo", "PKNAME,FSTYPE", p], capture_output=True, text=True).stdout.split()
                  + ["", ""])[:2]
    out(f"shrink {p} on {pk}: {fstype}, give {give // MIB} MiB")
    if f"/dev/{pk}" != disk or fstype != "ntfs":
        raise InstallError(T("Не получилось сжать раздел Windows: {0} — не раздел NTFS на этом диске. Диск не тронут", p))
    if give < FURROS_MIN:
        raise InstallError(T("На диске меньше 20 ГиБ свободного места: освободи место в Windows («Сжать том»)"))
    rc = subprocess.run(["ntfs-3g.probe", "--readwrite", p], capture_output=True).returncode
    out(f"ntfs-3g.probe {p}: {rc}")
    if rc != 0:
        raise InstallError(T("Windows не выключена до конца (включён «Быстрый запуск» или гибернация). "
                             "Загрузи Windows, выполни в командной строке от администратора powercfg /h off, "
                             "выключи компьютер через «Завершение работы» и запусти установку снова. "
                             "Диск не тронут"))
    table = disk_layout(disk)
    ss = int(table.get("sectorsize", 0))
    if ss not in (512, 1024, 2048, 4096) or table.get("label") != "gpt" or table.get("device") != disk:
        raise InstallError("Cannot verify NTFS disk geometry")
    old = next(x for x in table["partitions"] if x["node"] == p)
    num = int(Path(f"/sys/class/block/{name}/partition").read_text())
    cur = int(old["size"]) * ss
    smallest = ntfs_min_bytes(run(["ntfsresize", "--force", "--info-mb-only", p], check=False))
    if not smallest:
        raise InstallError(T("Не получилось сжать раздел Windows: ntfsresize не может его уменьшить (см. журнал). "
                             "Освободи место в Windows («Управление дисками» → «Сжать том»). Диск не тронут"))
    new = (cur - give) // MIB * MIB
    out(f"{p}: now {cur // MIB} MiB, smallest {smallest // MIB} MiB, new {new // MIB} MiB")
    if new < smallest + WIN_RESERVE:
        raise InstallError(T("Windows занимает слишком много места, столько не отдать: у Windows должно остаться "
                             "хотя бы {0} ГБ свободно. Выбери меньше. Диск не тронут", WIN_RESERVE // 1024 ** 3))
    if planner.enabled():
        approved = planner.call("--shrink", {"size": cur, "min": smallest, "bytes": give})
        if approved["new"] != new:
            raise InstallError("Partition size changed during planning")
    check_shrink_gap(int(old["start"]), cur, new, ss)
    # dry run: ntfsresize opens the volume read-only and says whether the real resize would work
    run(["ntfsresize", "--force", "--no-action", "--size", str(new), p])
    run(["sfdisk", "-N", str(num), "--no-act", disk], input=f",{new // ss}\n")
    out("partition table before:\n" + subprocess.run(["sfdisk", "-d", disk], capture_output=True, text=True).stdout)

    progress(41, "Сжимаю раздел Windows {0} (не выключай компьютер)", p)
    run(["ntfsresize", "--force", "--size", str(new), p])
    try:
        run(["sfdisk", "-N", str(num), disk], input=f",{new // ss}\n")
    except InstallError as error:
        raise InstallError(
            T("Файловая система NTFS уменьшена, но обновление таблицы разделов завершилось ошибкой. "
              "Сохрани журнал и проверь состояние раздела перед повторной установкой. {0}", error)
        ) from error
    run(["partprobe", disk], detail=True)
    run(["udevadm", "settle"], detail=True)
    after = next(x for x in disk_layout(disk)["partitions"] if x["node"] == p)
    out(f"after: {after}")
    same = all(after.get(k) == old.get(k) for k in ("start", "type", "uuid", "name", "attrs"))
    if not same or int(after["size"]) * ss != new:
        raise InstallError(T("Раздел Windows изменился не так, как ожидалось — установка остановлена. Ничего не "
                             "удаляй и сохрани журнал установки."))
    # read-only: fails if the filesystem doesn't fit the partition
    run(["ntfsresize", "--force", "--info", p])


def partition_alongside(plan):
    """Dual boot: FurrOS goes into the free space next to Windows. Nothing existing is touched:
    a 1 GiB /boot + the root partition are created in the biggest gap, Windows' EFI partition is shared."""
    disk = plan["disk"]
    if not is_uefi() and not DRY:
        raise InstallError(T("Установка рядом с Windows работает только в режиме UEFI"))
    protected = plan.get("_keep_windows")
    verify_windows_installation_source(plan)
    if protected:
        require_unused_device(plan["esp"])
    check_shared_esp(disk, plan.get("esp", ""))
    if protected:
        # The Windows staging path requires a full shutdown. Do not open its NTFS read-write.
        check_windows_shut_down(disk, skip=protected["source"])
    else:
        check_windows_shut_down(disk)
    if plan.get("shrink") and not DRY:
        shrink_windows(disk, plan["shrink"])
    first, last, ss = (2048, 2048 + 64 * 1024 ** 3 // 512 - 1, 512) if DRY else largest_free(disk)
    if (last - first + 1) * ss < FURROS_MIN:
        raise InstallError(T("На диске меньше 20 ГиБ свободного места: освободи место в Windows («Сжать том»)"))
    progress(42, "Создаю разделы FurrOS в свободном месте {0}", disk)
    request = dict(disk=disk, first=first, last=last, unit=ss, inside=boot_in_root(plan))
    if protected:
        verify_installation_devices(plan)
        verify_windows_installation_source(plan)
        request.update(preserve=disk_layout(disk), windows_uuid=protected["partuuid"],
                       windows_node=protected["source"], esp=plan["esp"])
    run(planner.call("--alongside", request)["cmd"], detail=True)
    run(["partprobe", disk], detail=True)
    run(["udevadm", "settle"], detail=True)
    if DRY:
        return (None, part(disk, 3), plan["esp"]) if boot_in_root(plan) else (
            part(disk, 3), part(disk, 4), plan["esp"]
        )
    verify_windows_installation_source(plan)
    devices = planner.call("--alongside", dict(request, table=disk_layout(disk)))["devices"]
    for node in devices:
        info = device_info(node)
        if info["type"] != "part" or info["pkname"] != Path(disk).name or info["ro"]:
            raise InstallError(f"Unexpected partition on {disk}: {node}")
    return (devices[0] if len(devices) == 2 else None), devices[-1], plan["esp"]


def is_live_medium(disk):
    """The stick FurrOS runs from: holds /run/archiso/bootmnt, the ISO itself (dd) or a Ventoy boot partition."""
    src = subprocess.run(["findmnt", "-no", "SOURCE", "/run/archiso/bootmnt"], capture_output=True, text=True).stdout.strip()
    rows = subprocess.run(["lsblk", "-lnpo", "PATH,FSTYPE,LABEL", disk], capture_output=True, text=True).stdout.splitlines()
    for row in rows:
        f = row.split(None, 2) + ["", ""]
        if (src and f[0] == src) or f[2].strip() == "VTOYEFI" or (f[1] == "iso9660" and f[2].upper().startswith("FURROS")):
            return True
    return False


def validate_manual_luks_selection(plan):
    targets = [plan.get(key, "") for key in ("root_part", "boot_part", "esp")]
    if (any(not isinstance(path, str) or not re.fullmatch(r"/dev/[a-zA-Z0-9._-]+", path) for path in targets)
            or len(set(targets)) != 3):
        raise InstallError(T("Для LUKS2 выбери три разных раздела: корень FurrOS, /boot и EFI."))
    if plan.get("manual_luks_format") != targets[:2]:
        raise InstallError(T("Подтверди форматирование корневого раздела и /boot на итоговом экране."))


def prepare_manual(plan):
    """Check selected partitions before formatting the root and optional dedicated /boot."""
    root, esp = plan.get("root_part", ""), plan.get("esp", "")
    boot = plan.get("boot_part") if plan.get("encrypt") else None
    if plan.get("encrypt"):
        validate_manual_luks_selection(plan)
    if DRY:
        return boot, root or "/dev/sda3", esp or "/dev/sda1"
    if not is_uefi():
        raise InstallError(T("Установка на свои разделы работает только в режиме UEFI"))
    if not root or not esp or root == esp:
        raise InstallError(T("Выбери раздел для FurrOS и раздел EFI"))
    ri, ei = device_info(root), device_info(esp)
    rtype, rsize, rpt = ri["type"], ri["size"], ri["parttype"] or ""
    etype, ept, efs = ei["type"], ei["parttype"] or "", ei["fstype"]
    out(f"manual: root {root} {rtype} {rsize} {rpt}; esp {esp} {etype} {ept} {efs}")
    if rtype != "part" or rpt.lower() in (ESP_GUID, MSR_GUID):
        raise InstallError(T("Раздел для FurrOS не подходит: выбери обычный раздел, не EFI и не служебный раздел Windows"))
    if int(rsize or 0) < FURROS_MIN:
        raise InstallError(T("Раздел для FurrOS меньше 20 ГиБ"))
    if etype != "part" or ept.lower() != ESP_GUID or efs != "vfat":
        raise InstallError(T("Выбранный раздел EFI не похож на раздел EFI (нужен тип «EFI System» и FAT32)"))
    devices = [ri, ei]
    if boot:
        bi = device_info(boot)
        devices.append(bi)
        if bi["type"] != "part" or not catalog.manual_luks_candidate(bi, boot=True):
            raise InstallError(T("Для /boot выбери отдельный раздел Linux от 1 ГиБ."))
        if not catalog.manual_luks_candidate(ri):
            raise InstallError(T("Для шифрования выбери корневой раздел Linux от 20 ГиБ."))
        identities = [info.get("maj:min") for info in devices]
        if any(not identity for identity in identities) or len(set(identities)) != 3:
            raise InstallError(T("Для LUKS2 выбери три разных раздела: корень FurrOS, /boot и EFI."))
        if ei.get("ro") in (True, "1"):
            raise InstallError(T("Раздел EFI доступен только для чтения."))
    parents = {info.get("pkname") for info in devices}
    if None in parents or "" in parents or any(is_live_medium(f"/dev/{parent}") for parent in sorted(parents)):
        raise InstallError(T("Это флешка, с которой запущена FurrOS: на неё ставить нельзя. Выбери другой диск"))
    for parent in sorted(parents):
        check_windows_shut_down(f"/dev/{parent}")
    if any(info.get("ro") in (True, "1") for info in devices):
        raise InstallError("A selected partition is read-only")
    if len({info.get("maj:min") for info in devices}) != len(devices):
        raise InstallError("Selected partitions overlap")
    if boot:
        if Path("/dev/mapper/cryptroot").exists():
            raise InstallError(T("Уже открыт зашифрованный том cryptroot. Закрой его перед установкой."))
        for device in (root, boot, esp):
            require_unused_device(device)
            types = run(["lsblk", "--list", "--noheadings", "--output", "TYPE", "--", device], detail=True).split()
            if types != ["part"]:
                raise InstallError(T("Раздел {0} используется другим устройством.", device))
    # the same look at the EFI partition as next to Windows: room for the loaders
    tmp = "/run/furros-esp-check"
    run(f"mkdir -p {tmp} && mount -o ro -t vfat {esp} {tmp}")
    try:
        st = os.statvfs(tmp)
        free = st.f_bavail * st.f_frsize
    finally:
        run(f"umount {tmp}", check=False)
    if free < ESP_MIN_FREE:
        raise InstallError(T("В разделе EFI меньше {0} МБ свободного места, загрузчик FurrOS туда не поместится. Диск не тронут",
                             ESP_MIN_FREE // 1024 ** 2))
    progress(42, "Готовлю раздел {0}", root)
    if not boot:
        run(["swapoff", root], check=False)
        run(["umount", "--all-targets", root], check=False)
    run(["udevadm", "settle"], detail=True)
    require_unused_device(root)
    run(["wipefs", "-af", root], detail=True)
    return boot, root, esp


def partition(plan):
    step("disk")
    verify_installation_devices(plan)
    if not DRY and plan.get("encrypt") and Path("/dev/mapper/cryptroot").exists():
        raise InstallError(T("Уже открыт зашифрованный том cryptroot. Закрой его перед установкой."))
    if plan.get("_keep_windows") and (plan.get("mode") != "alongside" or plan.get("shrink") is not None):
        raise InstallError("Installation started from Windows requires unallocated space")
    if plan.get("mode") == "alongside":
        boot, root, esp = partition_alongside(plan)
        return make_filesystems(plan, boot, root, esp)
    if plan.get("mode") == "manual":
        boot, root, esp = prepare_manual(plan)
        return make_filesystems(plan, boot, root, esp)
    disk = plan["disk"]
    uefi = is_uefi()
    if not DRY and int(device_info(disk)["size"]) < FURROS_MIN:
        raise InstallError(T("Слишком маленький: нужно хотя бы 20 ГиБ"))
    if not DRY and is_live_medium(disk):
        raise InstallError(T("Это флешка, с которой запущена FurrOS: на неё ставить нельзя. Выбери другой диск"))
    table = planner.call("--whole", dict(disk=disk, uefi=uefi))
    layout = table["layout"]
    progress(42, "Размечаю {0}", disk)
    release_disk(disk)
    verify_installation_devices(plan)
    run(["wipefs", "-af", disk], detail=True)
    run(["sgdisk", "--zap-all", disk], check=False)
    # --wipe-partitions: old file system signatures inside the new partitions go too (sfdisk(8))
    try:
        run(["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disk], input=layout)
    except InstallError:
        # the kernel couldn't re-read the table because something still held the disk (tester report 25.11):
        # free it once more and repeat
        verify_installation_devices(plan)
        release_disk(disk)
        time.sleep(2)
        verify_installation_devices(plan)
        run(["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disk], input=layout)
    run(["partprobe", disk], detail=True)
    run(["udevadm", "settle"], detail=True)
    if not DRY:
        verify_installation_devices(plan)
        planner.call("--whole", dict(disk=disk, uefi=uefi, table=disk_layout(disk)))
    if table["bios"]:
        run(["dd", "if=/dev/zero", "of=" + table["bios"], "bs=1M", "count=1", "conv=fsync", "status=none"])
    return make_filesystems(plan, table["boot"], table["root"], None)


def make_filesystems(plan, boot, root, esp):
    recipe = planner.call("--filesystems", dict(mode=plan["mode"], filesystem=plan.get("filesystem", "ext4"),
                          encrypt=plan.get("encrypt", False), swap=plan.get("swap", "zram"),
                          boot=boot, root=root, esp=esp))
    require_unused_device(root)
    if boot:
        require_unused_device(boot)
    if plan.get("encrypt"):
        progress(43, "Шифрую диск (LUKS2)")
    target = recipe["target"]
    for action in recipe["steps"]:
        cmd = action["cmd"]
        if cmd[0] in ("mkfs.ext4", "mkfs.btrfs") and cmd[-1] == target:
            progress(44, "Создаю файловые системы")
        secret = action.get("input") == "luks"
        run(cmd, input=plan["encrypt_password"] if secret else None, detail=not secret)
        if action.get("crypt"):
            plan["_crypt_open"] = True
        if "mount" in action:
            plan["_mounted_target"] = target if action["mount"] else None
    plan["_root_part"] = root
    plan["_target"] = target


def selected_app_bundles(plan):
    return [bundle for bundle in catalog.APP_BUNDLES if bundle["id"] in plan.get("apps", [])]


def skip_app_bundle(plan, bundle, error):
    offer_skip(T(bundle["name"]), error)
    plan["apps"].remove(bundle["id"])


def app_bundle_packages(plan, bundle):
    return planner.call("--bundle", dict(desktop=plan.get("desktop", ""), ui_lang=plan.get("ui_lang", "ru"),
                                         packages=bundle["packages"]))


def packages_for(plan, include_apps=True):
    bundles = selected_app_bundles(plan) if include_apps else []
    return planner.packages(plan, gpu_packages(plan), bundles, not DRY and not is_uefi())


def wants_multilib(plan):
    return any(b.get("multilib") and b["id"] in plan.get("apps", []) for b in catalog.APP_BUNDLES)


def gpu_packages(plan):
    """Graphics drivers for the cards in this machine (see src/drivers/furros_hw.py)."""
    if plan.get("offline"):
        embedded = SHARE / "repo"
        if not DRY and all(any(embedded.glob(f"{name}-[0-9]*.pkg.tar.zst")) for name in DRIVER_PACKAGES):
            hw = furros_hw.for_kernels(furros_hw.plan(), ["linux"])
            if hw.get("repo_packages"):
                plan["_gpu"] = {"repo_packages": hw["repo_packages"], "repo_card": hw["repo_card"]}
        return catalog.OFFLINE_GRAPHICS
    if DRY:
        return ["mesa"]
    kernel = plan.get("kernel", "linux")
    installed = ["linux"] + ([kernel] if kernel in ("linux-zen", "linux-lts") else [])
    hw = furros_hw.for_kernels(furros_hw.plan(multilib=wants_multilib(plan)), installed)
    plan["_gpu"] = hw
    for level, text, args in hw["notes"]:
        out(("✓ " if level == "ok" else "! ") + text.format(*args))
    return hw["packages"]


def missing_targets(targets, installed, groups):
    return planner.call("--missing", dict(targets=list(targets), installed=sorted(installed),
                        groups={key: sorted(items) for key, items in groups.items() if key in targets}))


def verify_installed(targets, groups=None):
    if not DRY:
        installed = set(run(["pacman", "-Qq"], chroot=True, detail=True, quiet=True).splitlines())
        if missing := missing_targets(targets, installed, groups or {}):
            raise InstallError(T("Не установлены пакеты: {0}", ", ".join(missing)))


def check_desktop_templates(home, desktop, *, installed=False):
    files = catalog.TILING_CONFIGS.get(desktop, ())
    if installed and desktop == "awesome":
        files += ("awesome/rc.lua",)
    for file in files:
        path = home / ".config" / file
        if not path.is_file() or path.stat().st_size == 0:
            raise InstallError(T("Отсутствует конфигурация {0}: {1}", desktop, file))
        if installed and file == "bspwm/bspwmrc" and not os.access(path, os.X_OK):
            raise InstallError(T("Файл запуска {0} не исполняемый: {1}", desktop, file))


def check_package_plan(plan):
    if DRY:
        return
    check_desktop_templates(SHARE / "skel" / plan["desktop"], plan["desktop"])
    progress(4, "Проверяю доступность пакетов")
    with tempfile.TemporaryDirectory(prefix="furros-package-plan-") as directory:
        database = Path(directory)
        if plan.get("offline"):
            config = local_package_config(database, OFFLINE_REPO, ("core", "extra"))
            pacman = ["pacman", "--config", str(config), "--dbpath", str(database)]
            run([*pacman, "-Sy", "--noconfirm"], detail=True)
        else:
            (database / "sync").symlink_to(PACMAN_SYNC, target_is_directory=True)
            pacman = ["pacman", "--dbpath", str(database)]
        resolve_package_plan(plan, pacman)


def resolve_package_plan(plan, pacman):
    available = set(run([*pacman, "-Slq"], detail=True, quiet=True).splitlines())
    groups = {}
    for line in run([*pacman, "-Sgg"], detail=True, quiet=True).splitlines():
        fields = line.split()
        if len(fields) == 2 and fields[1] in available:
            groups.setdefault(fields[0], set()).add(fields[1])
    plan["_package_groups"] = groups
    selectable = available | groups.keys()
    for bundle in selected_app_bundles(plan):
        if missing := sorted(set(app_bundle_packages(plan, bundle)) - selectable):
            skip_app_bundle(plan, bundle, T("Пакеты отсутствуют в репозиториях: {0}", ", ".join(missing)))
    required = packages_for(plan, include_apps=False)
    if missing := sorted(set(required) - selectable):
        raise InstallError(T("Пакеты отсутствуют в репозиториях: {0}", ", ".join(missing)))
    resolve = [*pacman, "-Sp", "--print-format", "%n", "--noconfirm"]

    def check_packages(packages):
        run([*resolve, *dict.fromkeys(packages)], env={"LC_ALL": "C"}, detail=True, quiet=True)

    try:
        check_packages(required)
    except InstallError as error:
        raise InstallError(T("Не удалось установить базовую систему: {0}", error)) from error
    app_packages = []
    for bundle in selected_app_bundles(plan):
        packages = app_bundle_packages(plan, bundle)
        if not packages:
            continue
        try:
            check_packages(required + app_packages + packages)
        except InstallError as error:
            skip_app_bundle(plan, bundle, error)
        else:
            app_packages.extend(packages)

    # Recalculate multilib and hardware selection after any skipped bundles.
    required = packages_for(plan, include_apps=False)
    targets = list(dict.fromkeys(required + app_packages))
    targets = check_additional_packages(plan, targets, check_packages)
    check_packages(targets)
    plan["_base_packages"] = targets


def signed_dependencies(archives):
    metadata = [run(["bsdtar", "-xOf", str(archive), ".PKGINFO"], detail=True, quiet=True)
                for archive in archives]
    try:
        return planner.call("--dependencies", metadata)
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error


def pin_project_mirrors(mirrorlist):
    # Installer previews can use a separate, already published package snapshot.
    version_file = SHARE / "repository-version"
    if not version_file.is_file():
        version_file = SHARE / "build-version"
    version = version_file.read_text().strip() if version_file.is_file() else None
    original = read_mirrorlist(mirrorlist)
    pinned = read_mirrorlist(mirrorlist, project_version=version)
    if pinned != original:
        mirrorlist.write_text(mirrorlist_text(pinned), encoding="utf-8")


def check_additional_packages(plan, targets, check_packages):
    repo = SHARE / "repo"
    work = plan["_work"]
    revoked = SHARE / "revoked-signers"
    plan["_wallpaper_player"] = None
    if (repo / "furros.fingerprint").is_file():
        with tempfile.TemporaryDirectory(prefix="furros-signatures-", dir=work) as directory:
            try:
                verifier = RepositoryVerifier(repo, revoked, Path(directory))
                verifier.verify(repo / "furros.db", repo / "furros.db.sig")
                names = required_furros_packages(repo, include_furrboot=not plan.get("_keep_windows"))
                archives = [signed_archive(repo, name) for name in names]
                for archive in archives:
                    verifier.verify(archive, archive.with_name(archive.name + ".sig"))
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                raise InstallError(T("Не удалось проверить подписи пакетов FurrOS: {0}", error)) from error
            targets += signed_dependencies(archives)
            if player := wallpaper_player(plan["desktop"]):
                try:
                    archive = signed_archive(repo, player)
                    verifier.verify(archive, archive.with_name(archive.name + ".sig"))
                    dependencies = signed_dependencies([archive])
                    check_packages(targets + dependencies)
                except (InstallError, OSError, ValueError, subprocess.SubprocessError) as error:
                    offer_skip(player, error)
                else:
                    targets += dependencies
                    plan["_wallpaper_player"] = player

    gpu = plan.get("_gpu") or {}
    if packages := gpu.get("repo_packages"):
        driver_packages = sorted(name for name in packages if name.startswith(("nvidia-580xx-", "lib32-nvidia-580xx-")))
        headers = [name for name in packages if name not in driver_packages]
        try:
            check_packages(targets + headers)
            if not plan.get("_nvidia_repo"):
                mirrorlist = None
                if not plan.get("offline"):
                    mirrorlist = work / "furros-mirrorlist"
                    archive = signed_archive(repo, "furros-mirrorlist")
                    mirrorlist.write_text(run(["bsdtar", "-xOf", str(archive), "etc/pacman.d/furros-mirrorlist"],
                                              detail=True, quiet=True) + "\n", encoding="utf-8")
                    pin_project_mirrors(mirrorlist)
                staging = work / "nvidia"
                staging.mkdir(exist_ok=True)
                plan["_nvidia_repo"] = driver_repository(repo, mirrorlist, revoked, driver_packages, staging)
            archives = [signed_archive(plan["_nvidia_repo"], name) for name in driver_packages]
            dependencies = signed_dependencies(archives)
            check_packages(targets + headers + dependencies)
        except (InstallError, ValueError, OSError) as error:
            offer_skip("NVIDIA 580xx", T("{0} · При пропуске останется драйвер nouveau.", error))
            gpu["repo_packages"] = []
        else:
            targets += headers + dependencies
    if gpu.get("broadcom"):
        kernels = ["linux"] + ([plan["kernel"]] if plan.get("kernel") in ("linux-zen", "linux-lts") else [])
        packages = furros_hw.broadcom_packages(kernels)
        try:
            check_packages(targets + packages)
        except InstallError as error:
            offer_skip("Broadcom Wi-Fi", error)
            gpu["broadcom"] = False
        else:
            targets += packages
    return list(dict.fromkeys(targets))


def local_package_config(directory, repository, repos, *, cache=None):
    conf = directory / "pacman-local.conf"
    text = ("[options]\nArchitecture = auto\nCheckSpace\nSigLevel = Required DatabaseOptional\n"
            f"CacheDir = {cache or repository}\n")
    for repo in repos:
        text += f"\n[{repo}]\nServer = {repository.as_uri()}\n"
    conf.write_text(text, encoding="utf-8")
    return conf


def package_manifest(pacman, targets):
    prefix = "FURROS-PACKAGE "
    manifest = run([*pacman, "-Sp", "--print-format", prefix + "%f %h", "--noconfirm", *targets],
                   env={"LC_ALL": "C"}, detail=True, quiet=True)
    try:
        return planner.call("--manifest", manifest)
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error


def prepare_package_cache(pacman, targets, cache):
    if not OFFLINE_REPO.is_dir() and not any(cache.iterdir()):
        return
    files = package_manifest(pacman, targets)
    result = planner.call("--check-cache", dict(directory=str(cache), offline=str(OFFLINE_REPO), files=files))
    removed = 0
    for name in result["invalid"]:
        target = cache / name
        if target.is_file() or target.is_symlink():
            target.unlink()
            removed += 1
        (cache / (name + ".sig")).unlink(missing_ok=True)
    for name in result["reuse"]:
        target = cache / name
        if not target.is_symlink():
            target.symlink_to(OFFLINE_REPO / name)
        source_sig = OFFLINE_REPO / (name + ".sig")
        target_sig = cache / source_sig.name
        if source_sig.is_file() and not (target_sig.exists() or target_sig.is_symlink()):
            target_sig.symlink_to(source_sig)
    reused = len(result["reuse"])
    if removed:
        out(f"Removed {removed} cached archives that failed SHA-256 verification before downloading.")
    if reused:
        out(f"Using {reused} matching package archives from the offline image.")


def verify_package_cache(pacman, targets, cache):
    files = package_manifest(pacman, targets)
    status = planner.call("--check-cache", dict(directory=str(cache), files=files))
    if status["invalid"]:
        raise InstallError("Missing or corrupt cached packages: " + ", ".join(status["invalid"][:5]))


def pending_package_bytes(pacman, targets):
    prefix = "FURROS-DOWNLOAD-SIZE "
    manifest = run([*pacman, "-Sp", "--print-format", prefix + "%s", "--noconfirm", *targets],
                   env={"LC_ALL": "C"}, detail=True, quiet=True)
    try:
        return planner.call("--download-size", manifest)
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error


def mirror_package_plan(pacman, targets, cache):
    prefix = "FURROS-MIRROR "
    with tempfile.TemporaryDirectory(prefix="furros-mirror-probe-") as directory:
        # Pacman reports remaining download bytes when it sees cached or partial files.
        # Probe the size of the whole archive with an empty cache.
        command = list(pacman)
        command[command.index("--cachedir") + 1] = directory
        output = run([*command, "-Sp", "--print-format", prefix + "%r %f %s", "--noconfirm", *targets],
                     env={"LC_ALL": "C"}, detail=True, quiet=True)
    return {name: tuple(entry) for name, entry in planner.call("--mirrors", output).items()
            if not (cache / name).is_file()}


def verify_package_availability(pacman, targets, cache):
    packages = mirror_package_plan(pacman, targets, cache)
    servers = {}
    for repo in {repo for repo, _ in packages.values()}:
        output = run(["pacman-conf", "--repo", repo, "Server"], detail=True, quiet=True)
        servers[repo] = list(dict.fromkeys(url for url in output.splitlines() if url.startswith("https://")))
    progress(10, "Проверяю доступность всех пакетов на зеркалах")
    failed = unavailable_packages(packages, servers, lambda done, total: progress(
        10 + 25 * done / total, "Проверяю доступность пакетов на зеркалах: {0}/{1}", done, total
    ))
    if failed:
        raise InstallError(T("Зеркала не подтвердили доступность {0} пакетов. Первые: {1}.",
                             len(failed), ", ".join(failed[:5])))


def check_package_cache_space(plan, pacman, targets, cache, target_cache):
    required = pending_package_bytes(pacman, targets) + 32 * 1024**2
    if required <= shutil.disk_usage(cache).free:
        return True
    if target_cache is not None:
        raise InstallError(T("На разделе не хватает места для загрузки пакетов."))
    step("download")
    verify_package_availability(pacman, targets, cache)
    plan["_download_on_target"] = True
    progress(40, "Пакеты доступны на зеркалах. Скачаю их после подготовки раздела.")
    return False


def prefetch_base_packages(plan, target_cache=None):
    if DRY:
        return
    directory = plan["_work"]
    database = directory / "db"
    database.mkdir(exist_ok=True)
    targets = plan["_base_packages"]
    repos = ("core", "extra", "multilib") if wants_multilib(plan) else ("core", "extra")
    offline = plan.get("offline")
    cache = OFFLINE_REPO if offline else target_cache or PACKAGE_CACHE
    repo = OFFLINE_REPO if offline else directory / "repo"
    download_start, verify_at = (45, 54) if target_cache is not None else (10, 40)
    conf = local_package_config(directory, repo, repos, cache=cache)
    local_cmd = ["pacman", "--config", str(conf), "--dbpath", str(database)]
    if offline:
        step("download")
        run([*local_cmd, "-Sy", "--noconfirm"], detail=True)
    else:
        cache.mkdir(mode=0o755, exist_ok=True)
        if cache.is_symlink() or cache.stat().st_uid != 0 or cache.stat().st_mode & 0o022:
            raise InstallError("Unsafe installer package cache directory")
        repo.mkdir(exist_ok=True)
        # The download and subsequent install use the same repository databases.
        if target_cache is None:
            shutil.copytree(PACMAN_SYNC, database / "sync")
        download_cmd = ["pacman", "--dbpath", str(database), "--cachedir", str(cache)]
        prepare_package_cache(download_cmd, targets, cache)
        if not check_package_cache_space(plan, download_cmd, targets, cache, target_cache):
            return
        step("download")
        progress(download_start, "Скачиваю пакеты с зеркал Arch Linux")
        with package_progress(cache, download=(download_start, verify_at), install=(verify_at, verify_at)) as status:
            download = ["stdbuf", "-oL", *download_cmd, "-Sw", "--noconfirm"]
            try:
                run_package_download([*download, *targets], download_start, stream=status.on_line)
            except StalePackagesError:
                if target_cache is not None:
                    raise
                # Pacman's DownloadUser must reach sync to write into its own download directory.
                for path in (directory, database, database / "sync"):
                    path.chmod(0o711)
                run_package_download([*download_cmd, "-Syy", "--noconfirm"], download_start)
                resolve_package_plan(plan, download_cmd)
                targets = plan["_base_packages"]
                repos = ("core", "extra", "multilib") if wants_multilib(plan) else ("core", "extra")
                conf = local_package_config(directory, repo, repos, cache=cache)
                prepare_package_cache(download_cmd, targets, cache)
                if not check_package_cache_space(plan, download_cmd, targets, cache, target_cache):
                    return
                run_package_download([*download, *targets], download_start, stream=status.on_line)
        for name in repos:
            for suffix in (".db", ".db.sig"):
                source = database / "sync" / (name + suffix)
                if source.is_file():
                    shutil.copyfile(source, repo / source.name)
    progress(verify_at, "Проверяю подписи и целостность пакетов")
    verify_package_cache(local_cmd, targets, cache)
    run([*local_cmd, "-Sw", "--noconfirm", *targets], env={"LC_ALL": "C"}, detail=True)
    plan["_package_config"] = conf


@contextmanager
def package_progress(cache, report=progress, **ranges):
    status = PackageProgress(cache, report, **ranges)
    done = threading.Event()

    def watch():
        while not done.wait(2):
            status.sample()

    monitor = threading.Thread(target=watch, daemon=True)
    monitor.start()
    try:
        yield status
    finally:
        done.set()
        monitor.join()


def install_packages(plan):
    pkgs = plan.get("_base_packages") or packages_for(plan, include_apps=False)
    groups = plan.get("_package_groups", {})
    if plan.get("_download_on_target"):
        if not plan["_mounted_target"] or not os.path.ismount(MNT):
            raise InstallError(f"Installation target is not mounted at {MNT}")
        with tempfile.TemporaryDirectory(prefix=".furros-package-cache-", dir=MNT) as directory:
            cache = Path(directory)
            cache.chmod(0o755)
            prefetch_base_packages(plan, cache)
            install_base_packages(plan, pkgs, groups, cache)
    else:
        install_base_packages(plan, pkgs, groups, OFFLINE_REPO if plan.get("offline") else PACKAGE_CACHE)
    if wants_multilib(plan):
        run(r"sed -i '/^#\[multilib\]/,+1 s/^#//' " + f"{MNT}/etc/pacman.conf")
    run(f"sed -i 's/^#Color/Color\\nILoveCandy/' {MNT}/etc/pacman.conf")
    run(["cp", str(MIRRORLIST), str(MNT / "etc/pacman.d/mirrorlist")])
    if plan.get("offline") and plan.get("live_apps"):
        install_live_apps(plan)


def install_live_apps(plan):
    """Keep the ISO transaction local. Download extras into the target before installing them."""
    selection = dict(plan, apps=plan["live_apps"])
    targets = list(dict.fromkeys(pkg for bundle in selected_app_bundles(selection)
                                 for pkg in app_bundle_packages(selection, bundle)))
    progress(68, "Скачиваю выбранные программы")
    try:
        if not DRY and not prioritize_mirrorlist(MNT / MIRRORLIST.relative_to("/")):
            raise InstallError(T("Нет доступных зеркал Arch Linux"))
        if wants_multilib(selection):
            run(r"sed -i '/^#\[multilib\]/,+1 s/^#//' /etc/pacman.conf", chroot=True)
        run_package_download(["pacman", "-Syuw", "--needed", "--noconfirm", *targets], 68, chroot=True)
    except InstallError as error:
        offer_skip(T("Дополнительные программы"), error)
        return
    progress(68, "Устанавливаю выбранные программы")
    run(["pacman", "-Su", "--needed", "--noconfirm", *targets], chroot=True, detail=True)
    plan["apps"] = selection["apps"]


def install_base_packages(plan, pkgs, groups, cache):
    step("packages")
    start = 55 if plan.get("_download_on_target") else 44
    progress(start, "Готовлю установку пакетов")
    request = dict(config=str(plan.get("_package_config", "")), packages=pkgs, target=plan.get("_mounted_target"))
    with package_progress(cache, install=(start, 68)) as status:
        try:
            run([str(planner.BINARY), "--install-base"], input=json.dumps(request), stream=status.on_line, detail=True)
            verify_installed(pkgs, groups)
        except InstallError as error:
            raise InstallError(T("Не удалось установить базовую систему: {0}", error)) from error


def release_disk(disk):
    """Release live-session mounts and swap on the selected disk only."""
    if DRY:
        return
    devices = run(["lsblk", "-lnpo", "PATH", disk]).splitlines()
    for device in reversed(devices[1:]):
        run(["swapoff", device], check=False)
        run(["umount", "--all-targets", device], check=False)
        if device == "/dev/mapper/cryptroot":
            run(["cryptsetup", "close", "cryptroot"])
    run(["udevadm", "settle"], detail=True)
    require_unused_device(disk)


# These stock app-menu shortcuts share the key used by the XKB layout switch.
SUPER_SPACE_BINDS = {
    "niri/config.kdl": r"/^\s*Mod+Space {/d",
    "hypr/hyprland.lua": r'/^hl\.bind(mod \.\. " + Space"/d',
    "sway/config": r"/^bindsym \$mod+space exec/d",
    "i3/config": r"/^bindsym \$mod+space exec/d",
    "qtile/config.py": r'/Key(\[mod\], "space"/d',
    "sxhkd/sxhkdrc": r"s/^super + {d,space}$/super + d/",
}


def free_super_space():
    """The user switches layouts with Super+Space: the compositor would grab that key for the app menu first,
    so the layout never changes. Drop those bindings (the menu is still on Super+D); in Awesome Super+Space picks
    the next window layout, which moves to Super+Alt+Space."""
    for rel, expr in SUPER_SPACE_BINDS.items():
        conf = MNT / "etc/skel/.config" / rel
        if conf.exists():
            run(["sed", "-i", expr, str(conf)])
    rc = MNT / "etc/skel/.config/awesome/rc.lua"
    if rc.exists():
        run(["sed", "-i", r'/awful\.layout\.inc( *1)/ s/{ *modkey, *}, *"space"/{ modkey, "Mod1" }, "space"/', str(rc)])


FURROS_PACKAGES = ["furros-mirrorlist", "furros-branding", "furros-wallpapers", "furros-staya", "furros-academy",
                   "furros-drivers"]


def bundles_furrboot(repo):
    # A leftover signature is still evidence of an incomplete repository.
    return any(repo.glob("furrboot-[0-9r]*.pkg.tar.zst")) or any(repo.glob("furrboot-[0-9r]*.pkg.tar.zst.sig"))


def required_furros_packages(repo, *, include_furrboot=True):
    names = ["furros-keyring", *FURROS_PACKAGES]
    if include_furrboot and bundles_furrboot(repo):
        names.append("furrboot")
    return names


def wallpaper_player(desktop):
    if desktop == "kde":
        return "plasma6-wallpapers-smart-video-wallpaper-reborn"
    if desktop in catalog.X11_VIDEO_DESKTOPS:
        return "xwinwrap-git"
    if desktop in catalog.VIDEO_DESKTOPS:
        return "mpvpaper"
    return None


def signed_archive(repo, name):
    candidates = list(repo.glob(f"{name}-[0-9r]*.pkg.tar.zst"))
    if (len(candidates) != 1 or not candidates[0].is_file()
            or not candidates[0].with_name(candidates[0].name + ".sig").is_file()):
        raise InstallError(T("В ISO отсутствует пакет или его подпись: {0}", name))
    return candidates[0]


def install_signed_archives(repo, names, staging, *, overwrite_skel=False):
    inside = "/" + staging.relative_to(MNT).as_posix()
    archives = []
    for name in names:
        archive = signed_archive(repo, name)
        for source in (archive, archive.with_name(archive.name + ".sig")):
            if source.parent != staging:
                shutil.copyfile(source, staging / source.name)
        archives.append(f"{inside}/{archive.name}")
    original = (MNT / "etc/pacman.conf").read_text()
    signature_conf = planner.call("--local-signatures", original)
    (staging / "pacman.conf").write_text(signature_conf)
    overwrite = ["--overwrite", "/etc/skel/*", "--overwrite", "/etc/xdg/*",
                 "--overwrite", "/etc/dconf/*"] if overwrite_skel else []
    run(["pacman", "-U", "--config", f"{inside}/pacman.conf", "--noconfirm", "--needed",
         *overwrite, *archives], chroot=True, env={"LC_ALL": "C"}, detail=True)
    verify_installed(names)


def install_furros_repo(repo, player, *, include_furrboot=True):
    """Install signed packages and the trust anchor carried by the installation medium."""
    fingerprint = (repo / "furros.fingerprint").read_text().strip().upper()
    revoked = (SHARE / "revoked-signers").read_text().splitlines()
    try:
        fingerprint = planner.call("--repo-key", dict(fingerprint=fingerprint, revoked=revoked))
    except planner.PlanningError as error:
        raise InstallError(str(error)) from error

    names = required_furros_packages(repo, include_furrboot=include_furrboot)
    with tempfile.TemporaryDirectory(prefix="furros-repo-", dir=MNT / "var/tmp") as tmp:
        staging = Path(tmp)
        inside = "/" + staging.relative_to(MNT).as_posix()
        shutil.copyfile(repo / "furros.gpg", staging / "furros.gpg")
        run(["pacman-key", "--add", f"{inside}/furros.gpg"], chroot=True)
        run(["pacman-key", "--lsign-key", fingerprint], chroot=True)
        install_signed_archives(repo, names, staging, overwrite_skel=True)
        if player:
            try:
                install_signed_archives(repo, [player], staging)
            except InstallError as error:
                run(["pacman", "-Dk"], chroot=True, env={"LC_ALL": "C"}, detail=True)
                offer_skip(player, error)


def seed_repository_database():
    """Publish a verified database only after all package transactions have finished."""
    repo = SHARE / "repo"
    sync = MNT / "var/lib/pacman/sync"
    sync.mkdir(parents=True, exist_ok=True)
    names = ("furros.db.sig", "furros.db")
    if any((sync / name).exists() or (sync / name).is_symlink() for name in names):
        return
    with tempfile.TemporaryDirectory(prefix=".furros-", dir=sync) as tmp:
        staging = Path(tmp)
        for name in names:
            shutil.copyfile(repo / name, staging / name)
            (staging / name).chmod(0o644)
        with tempfile.TemporaryDirectory(prefix="furros-signatures-") as home:
            verifier = RepositoryVerifier(repo, SHARE / "revoked-signers", Path(home))
            verifier.verify(staging / "furros.db", staging / "furros.db.sig")
        for name in names:
            (staging / name).replace(sync / name)


def enable_furros_repository():
    # Register only after the package transactions: a new target has no FurrOS sync database yet.
    mirrorlist = MNT / "etc/pacman.d/furros-mirrorlist"
    try:
        pin_project_mirrors(mirrorlist)
    except (OSError, ValueError):
        out("FurrOS packages were installed from the ISO. No online repository was enabled.")
        return
    seed_repository_database()
    conf = MNT / "etc/pacman.conf"
    original = conf.read_text()
    if not re.search(r"(?m)^\s*\[furros\]\s*$", original):
        conf.write_text(original + "\n[furros]\nSigLevel = Required\nInclude = /etc/pacman.d/furros-mirrorlist\n")


def copy_furros_files(plan):
    step("branding")
    progress(70, "Переношу оформление FurrOS")
    repo = SHARE / "repo"
    de = catalog.desktop(plan["desktop"])
    if not DRY and (repo / "furros.fingerprint").is_file():
        if plan.get("_keep_windows"):
            install_furros_repo(repo, plan.get("_wallpaper_player"), include_furrboot=False)
        else:
            install_furros_repo(repo, plan.get("_wallpaper_player"))
        plan["_furros_repo_installed"] = True
        files = []
    else:  # an ISO without the repository: copy the files like before
        files = [] if DRY else (SHARE / "files.list").read_text().splitlines()
    for f in files:
        src = Path(f)
        if not src.exists():
            continue
        dst = Path(str(MNT) + f)
        dst.parent.mkdir(parents=True, exist_ok=True)
        if src.is_dir():
            shutil.copytree(src, dst, symlinks=True, dirs_exist_ok=True)
        else:
            shutil.copy2(src, dst, follow_symlinks=False)
    bg = "/usr/share/backgrounds/furros"
    wp = plan.get("wallpaper", "furros-default.png")
    video = plan.get("wallpaper_video")
    # animated wallpapers keep their still frame next to the video; it is used for the lock screen
    # and on desktops that can't play video. A static wallpaper (or a video that isn't there) uses the plain file,
    # so the login screen never ends up pointing at a missing picture
    animated = video or any(wp == f"{stem}.png" for stem, _, _ in catalog.ANIMATED)
    still = f"{bg}/animated/{wp}" if animated else f"{bg}/{wp}"
    if de["id"] not in catalog.VIDEO_DESKTOPS:
        video = plan["wallpaper_video"] = ""
    video_path = f"{bg}/animated/{video}" if video else ""
    if plan.get("offline") and video:
        video_path = plan["wallpaper_video"] = ""
    elif video and not DRY and not (MNT / video_path.lstrip("/")).is_file():
        manifest_path = MNT / bg.lstrip("/") / "animated/video-manifest.json"
        manifest = load_video_manifest(manifest_path)
        downloaded = f"/var/lib/furros/wallpapers/{video}"
        if video in manifest["videos"]:
            progress(71, "Скачиваю живые обои из интернета. Подожди немного…")
        if fetch_video(manifest, video, MNT / downloaded.lstrip("/")):
            video_path = downloaded
        else:
            video_path = plan["wallpaper_video"] = ""
            warn("Не удалось скачать живые обои. Будет показан статичный кадр.")
    if not DRY and not (MNT / still.lstrip("/")).is_file():
        still = f"{bg}/furros-default.png"
    run(f"ln -sf {still} {MNT}{bg}/current.png")
    write("/etc/furros/settings.conf",
          f"DESKTOP={de['id']}\nWALLPAPER={bg}/current.png\n"
          f"WALLPAPER_VIDEO={video_path}\n"
          f"ACADEMY_ON_FIRST_LOGIN={'1' if plan.get('academy', True) else '0'}\n"
          f"FASTFETCH={'1' if plan.get('fastfetch', True) else '0'}\nUI_LANG={plan.get('ui_lang', 'ru')}\n"
          # the kernel picked in the installer: the default entry of the boot menu (furrboot-update)
          f"KERNEL={plan.get('kernel', 'linux')}\n")
    if not DRY:
        shell = MNT / "etc/furros/bashrc"
        if shell.is_file():
            original = shell.read_text()
            updated = terminal_settings(original)
            if updated != original:
                shell.write_text(updated)
    # desktop-specific dotfiles go to /etc/skel before the user is created
    skel = SHARE / "skel" / de["id"]
    if skel.exists() and not DRY:
        shutil.copytree(skel, MNT / "etc/skel", dirs_exist_ok=True)
        if de["id"] == "hyprland":
            shutil.copytree(skel, MNT / "usr/share/furros/skel/hyprland", dirs_exist_ok=True)
    localize_skel(plan.get("ui_lang", "ru"))
    run("/usr/local/bin/furros-brand", chroot=True)
    lang = plan.get("ui_lang", "ru")
    run(f"cp {MNT}/usr/share/furros/fastfetch/config.{lang}.jsonc {MNT}/etc/xdg/fastfetch/config.jsonc", check=False)


# the few words the shipped configs show on screen, in the language chosen in the installer (Russian in the files)
SKEL_TEXT = {
    ".config/hypr/hyprlock.conf": [("Привет, $USER 🐾", {"en": "Hi, $USER 🐾", "pl": "Cześć, $USER 🐾", "es": "Hola, $USER 🐾"}),
                                   ("Пароль…", {"en": "Password…", "pl": "Hasło…", "es": "Contraseña…"})],
    ".config/wofi/config": [("Найти приложение…", {"en": "Find an app…", "pl": "Znajdź aplikację…", "es": "Buscar aplicación…"})],
}


def localize_skel(lang):
    if lang == "ru" or DRY:
        return
    for rel, pairs in SKEL_TEXT.items():
        f = MNT / "etc/skel" / rel
        if not f.exists():
            continue
        text = f.read_text(encoding="utf-8")
        for ru, tr in pairs:
            text = text.replace(ru, tr.get(lang, tr["en"]))
        f.write_text(text, encoding="utf-8")


NVIDIA_MODULES = ["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"]


def nvidia_legacy_driver(plan):
    """Offer nouveau if the optional legacy driver cannot be installed safely."""
    gpu = plan.get("_gpu") or {}
    pkgs = gpu.get("repo_packages")
    if not pkgs or DRY:
        return
    progress(72, "Ставлю драйвер NVIDIA для {0}", gpu.get("repo_card", "NVIDIA"))
    driver_packages = {name for name in pkgs if name.startswith(("nvidia-580xx-", "lib32-nvidia-580xx-"))}
    try:
        with tempfile.TemporaryDirectory(prefix="furros-nvidia-", dir=MNT / "var/tmp") as tmp:
            staging = Path(tmp)
            repo = plan["_nvidia_repo"]
            headers = [name for name in pkgs if name not in driver_packages]
            verify_installed(headers)
            install_signed_archives(repo, sorted(driver_packages), staging)
        chosen = plan.get("kernel", "linux")
        if chosen not in dkms_kernels("nvidia"):
            raise InstallError(T("DKMS не собрал модуль {0} для ядра {1}.", "nvidia", chosen))
    except (InstallError, NvidiaRepoError, OSError) as error:
        if not DRY:
            installed = set(run(["pacman", "-Qq"], chroot=True, detail=True).splitlines())
            # The proprietary utilities blacklist nouveau. Remove them before offering to proceed.
            if installed_driver := sorted(installed & driver_packages):
                run(["pacman", "-R", "--noconfirm", *installed_driver], chroot=True, env={"LC_ALL": "C"}, detail=True)
            run(["pacman", "-Dk"], chroot=True, env={"LC_ALL": "C"}, detail=True)
            verify_installed(plan.get("_base_packages", []), plan.get("_package_groups", {}))
        offer_skip("NVIDIA 580xx", T("{0} · При пропуске останется драйвер nouveau.", error))
        return
    gpu["early_kms"], gpu["drop_kms"] = NVIDIA_MODULES, True


def dkms_kernels(module):
    result = set()
    for path in MNT.glob(f"usr/lib/modules/*/updates/dkms/{module}.ko*"):
        try:
            result.add((path.parents[2] / "pkgbase").read_text().strip())
        except OSError:
            continue
    return result


def broadcom_driver(plan):
    if not (plan.get("_gpu") or {}).get("broadcom"):
        return
    kernels = ["linux"]
    if plan.get("kernel") in ("linux-zen", "linux-lts"):
        kernels.append(plan["kernel"])

    progress(73, "Настраиваю Wi-Fi Broadcom")
    packages = furros_hw.broadcom_packages(kernels)
    try:
        if DRY:
            return
        verify_installed(packages)
        for release, built in furros_hw.module_kernel_versions(MNT, kernels, "wl").items():
            if not built:
                run(["dkms", "autoinstall", "-k", release], check=False, chroot=True, env={"LC_ALL": "C"})
        built = dkms_kernels("wl")
        if set(kernels) - built:
            run(["dkms", "status"], check=False, chroot=True, env={"LC_ALL": "C"})
            for log in sorted((MNT / "var/lib/dkms/broadcom-wl").glob("**/make.log")):
                try:
                    out(f"{log.relative_to(MNT)}:\n" + "\n".join(log.read_text(errors="replace").splitlines()[-25:]))
                except OSError as error:
                    out(f"! {error}")
        if not built.intersection(kernels):
            raise InstallError(T("DKMS не собрал модуль {0} для ядра {1}.", "wl", ", ".join(kernels)))
        if missing := sorted(set(kernels) - built):
            out(f"! Broadcom module missing for: {', '.join(missing)}")
            warn("Драйвер Broadcom собрался только для части ядер. Если Wi-Fi недоступен, выбери другое ядро в меню загрузки.")
    except InstallError as error:
        if not DRY:
            installed = set(run(["pacman", "-Qq"], chroot=True, detail=True).splitlines())
            if "broadcom-wl-dkms" in installed:
                run(["pacman", "-R", "--noconfirm", "broadcom-wl-dkms"], chroot=True, env={"LC_ALL": "C"}, detail=True)
                plan["_base_packages"] = [pkg for pkg in plan["_base_packages"] if pkg != "broadcom-wl-dkms"]
            run(["pacman", "-Dk"], chroot=True, env={"LC_ALL": "C"}, detail=True)
        offer_skip("Broadcom Wi-Fi", error)
        warn("Драйвер Wi-Fi Broadcom не удалось настроить. После перезагрузки подключись по кабелю или через USB-модем телефона и запусти sudo furros-drivers --install.")


def configure(plan):
    step("system")
    progress(74, "Настраиваю язык, время и имя компьютера")
    generated = run(["genfstab", "-U", str(MNT)], quiet=True, detail=True, env={"LC_ALL": "C"})
    if not DRY:
        fstab = MNT / "etc/fstab"
        existing = fstab.read_text() if fstab.exists() else ""
        write("/etc/fstab", planner.call("--fstab", dict(text=existing + "\n" + generated, shared=shared_esp(plan))))
    # file managers mount Windows disks through udisks, which prefers the ntfs3 kernel driver: it has no guard against a
    # hibernated Windows (Fast Startup), writing there can corrupt it. "ntfs" goes through mount.ntfs = ntfs-3g, which
    # refuses to write to a hibernated Windows (Arch wiki, Dual boot with Windows#Fast Startup and hibernation; udisks)
    write("/etc/udisks2/mount_options.conf", "[defaults]\nntfs_drivers=ntfs\n")
    tz = plan.get("timezone", "Europe/Moscow")
    run(["ln", "-sf", f"/usr/share/zoneinfo/{tz}", "/etc/localtime"], chroot=True)
    if plan.get("mode") == "alongside" or windows_on_any_disk():
        # Windows keeps the hardware clock in local time: do the same, or the clock jumps after every switch.
        # Also when Windows sits on another disk and FurrOS took a whole disk of its own (Arch wiki, System time)
        run(["hwclock", "--systohc", "--localtime"], chroot=True, check=False)
    else:
        run(["hwclock", "--systohc"], chroot=True, check=False)
    loc = plan.get("locale", "ru_RU.UTF-8")
    if loc not in dict(catalog.LOCALES):
        loc = "en_US.UTF-8"
    layouts = plan.get("layouts", ["us", "ru"])
    toggle = plan.get("layout_toggle", "grp:alt_shift_toggle")
    settings = planner.call("--locale", dict(layouts=layouts, toggle=toggle, locale=loc, desktop=plan["desktop"]))
    write("/etc/locale.gen", settings["generate"])
    run(["locale-gen"], chroot=True)
    for path, content in settings["files"].items():
        write(path, content)
    niri = MNT / "etc/skel/.config/niri/config.kdl"
    if niri.exists():
        run(["sed", "-i", settings["niri"], str(niri)])
    if plan["desktop"] == "awesome" and not DRY:
        stock_awesome = (MNT / "etc/xdg/awesome/rc.lua").read_text(encoding="utf-8")
        write("/etc/skel/.config/awesome/rc.lua", awesome_config(stock_awesome))
    input_method(plan, catalog.system_language(loc)[3], layouts)
    if toggle == "grp:win_space_toggle":
        free_super_space()
    host = plan.get("hostname", "furros")
    write("/etc/hostname", host + "\n")
    write("/etc/hosts", f"127.0.0.1 localhost\n::1 localhost\n127.0.1.1 {host}.localdomain {host}\n")

    # everyday responsiveness (the same knobs Fedora and CachyOS ship)
    # - small dirty-page limits: copying to a slow USB stick no longer freezes the whole desktop
    write("/etc/sysctl.d/80-furros-desktop.conf",
          "vm.dirty_bytes = 268435456\nvm.dirty_background_bytes = 67108864\n")
    # - BFQ keeps a spinning disk responsive under load; SSD/NVMe keep the kernel default
    write("/etc/udev/rules.d/60-furros-ioscheduler.rules",
          'ACTION=="add|change", KERNEL=="sd[a-z]*|mmcblk[0-9]*", ATTR{queue/rotational}=="1", '
          'ATTR{queue/scheduler}="bfq"\n')
    # - hardening from the Lynis audit that costs a desktop nothing (Ubuntu/Fedora do the same):
    #   rare network protocols with a history of kernel holes are never loaded,
    #   ICMP redirects and source routing are ignored (route spoofing on foreign Wi-Fi), kernel addresses hidden
    write("/etc/modprobe.d/80-furros-hardening.conf",
          "".join(f"install {m} /bin/false\n" for m in ("dccp", "sctp", "rds", "tipc")))
    write("/etc/sysctl.d/80-furros-hardening.conf",
          "kernel.kptr_restrict = 2\n"
          "net.ipv4.conf.all.accept_redirects = 0\nnet.ipv4.conf.default.accept_redirects = 0\n"
          "net.ipv6.conf.all.accept_redirects = 0\nnet.ipv6.conf.default.accept_redirects = 0\n"
          "net.ipv4.conf.all.send_redirects = 0\nnet.ipv4.conf.default.send_redirects = 0\n"
          "net.ipv4.conf.all.accept_source_route = 0\nnet.ipv6.conf.all.accept_source_route = 0\n")
    # - the journal never eats more than 200 MB of disk
    write("/etc/systemd/journald.conf.d/80-furros.conf", "[Journal]\nSystemMaxUse=200M\n")
    # - systemd-oomd: when memory runs out, close the runaway app instead of freezing the whole system
    #   (Fedora's defaults: memory pressure in the user session, swap almost full system-wide)
    write("/etc/systemd/system/user@.service.d/80-furros-oomd.conf",
          "[Service]\nManagedOOMMemoryPressure=kill\nManagedOOMMemoryPressureLimit=50%\n")
    write("/etc/systemd/system/-.slice.d/80-furros-oomd.conf", "[Slice]\nManagedOOMSwap=kill\n")

    swap = planner.call("--swap", dict(swap=plan.get("swap", "zram"), size=plan.get("swap_size_mb", 4096),
                                       filesystem=plan.get("filesystem", "ext4")))
    for path, content in swap["files"].items():
        write(path, content)
    for command in swap["steps"]:
        run(command, detail=True)
    if swap["entry"] and not DRY:
        with (MNT / "etc/fstab").open("a") as f:
            f.write(swap["entry"])

    progress(77, "Собираю initramfs с заставкой Лапы")
    gpu = plan.get("_gpu") or {}
    for name, text in (gpu.get("modprobe") or {}).items():
        write(f"/etc/modprobe.d/{name}", text)  # before mkinitcpio: the modconf hook copies them in
    if gpu.get("early_kms"):
        # proprietary NVIDIA: load it from the initramfs so the boot splash and the login screen work
        write("/etc/mkinitcpio.conf.d/furros-nvidia.conf", f"MODULES=({' '.join(gpu['early_kms'])})\n")
        # sleep/resume: the classic "black screen after waking up" on NVIDIA. The Arch wiki fix: keep the video memory
        # across suspend and run NVIDIA's own suspend/hibernate/resume helpers (harmless if the package enabled them)
        write("/etc/modprobe.d/80-furros-nvidia-sleep.conf", "options nvidia NVreg_PreserveVideoMemoryAllocations=1\n")
        for unit in ("nvidia-suspend", "nvidia-hibernate", "nvidia-resume"):
            run(["systemctl", "enable", f"{unit}.service"], chroot=True, check=False)
    if snapshots_on(plan):
        write("/etc/initcpio/install/sd-volatile", SD_VOLATILE_HOOK, 0o644)
    hooks = planner.call("--hooks", dict(drop_kms=bool(gpu.get("drop_kms")), encrypt=plan.get("encrypt", False),
                                         snapshots=snapshots_on(plan)))
    write("/etc/mkinitcpio.conf.d/furros.conf", hooks)
    run(["mkinitcpio", "-P"], chroot=True)


SD_VOLATILE_HOOK = """#!/bin/bash
# FurrOS: lets systemd.volatile=overlay work in a systemd initramfs, so a read-only Btrfs snapshot picked in the
# boot menu gets a writable tmpfs layer on top (changes are gone after a reboot). grub-btrfs-overlayfs is a
# busybox runtime hook and never runs with the systemd hook.
build() {
    add_module overlay
    add_binary /usr/lib/systemd/systemd-volatile-root
    add_systemd_unit systemd-volatile-root.service
}

help() {
    echo "Boot read-only snapshots with a writable overlay (systemd.volatile=overlay)."
}
"""


def snapshots_on(plan):
    return "snapshots" in plan.get("apps", []) and plan.get("filesystem") == "btrfs"


def users(plan):
    step("user")
    progress(80, "Создаю пользователя")
    account = planner.account(plan)
    run(account["create"], chroot=True)
    if not DRY:
        check_desktop_templates(MNT / "home" / plan["username"], plan["desktop"], installed=True)
    for user in account["passwords"]:
        run(["chpasswd"], input=f"{user}:{plan['password']}\n", chroot=True)
    if account["lock"]:
        run(["passwd", "-l", "root"], chroot=True)
    if DRY or (MNT / account["avatar"].lstrip("/")).exists():
        for command in account["icons"]:
            run(command, chroot=True, check=False)
        write(*account["profile"])
    write("/etc/sudoers.d/10-furros", account["sudoers"], 0o440)
    run(account["dirs"], chroot=True, check=False)


def input_method(plan, im, layouts):
    """Chinese, Japanese, Korean, Vietnamese: an input method on top of the keyboard layouts. Fcitx 5 with the
    environment fcitx-im.org recommends per session type ("Using Fcitx 5 on Wayland"): X11 sets the GTK/Qt/SDL
    modules; Wayland only XMODIFIERS (+ Qt's), KDE starts it as its virtual keyboard. GNOME uses IBus, which
    GNOME Shell has built in. The packages come from packages_for()."""
    if im not in catalog.INPUT_METHODS:
        return
    de = catalog.desktop(plan["desktop"])
    if de["id"] == "console":
        return
    if de["id"] == "gnome":
        engine = catalog.INPUT_METHODS[im]["ibus"][1]
        kb, var = catalog.xkb_split(layouts)
        src = [f"('xkb', '{l}{'+' + v if v else ''}')" for l, v in zip(kb.split(","), var.split(","))]
        src.append(f"('ibus', '{engine}')")
        if not (MNT / "etc/dconf/profile/user").exists():
            write("/etc/dconf/profile/user", "user-db:user\nsystem-db:local\n")
        write("/etc/dconf/db/local.d/20-furros-input-sources",
              f"[org/gnome/desktop/input-sources]\nsources=[{', '.join(src)}]\n")
        return   # desktop_setup() runs `dconf update` for GNOME
    env = ["XMODIFIERS=@im=fcitx"]
    if de["id"] == "kde":
        run(["kwriteconfig6", "--file", "/etc/xdg/kwinrc", "--group", "Wayland", "--key", "InputMethod",
             "/usr/share/applications/org.fcitx.Fcitx5.desktop"], chroot=True, check=False)
    elif de["x11"]:
        env += ["GTK_IM_MODULE=fcitx", "QT_IM_MODULE=fcitx", "SDL_IM_MODULE=fcitx"]
    else:
        env += ["QT_IM_MODULE=fcitx", "QT_IM_MODULES=wayland;fcitx"]
    run(f"printf '%s\n' {' '.join(shlex.quote(e) for e in env)} >> {MNT}/etc/environment")
    # the full desktops start it through /etc/xdg/autostart (fcitx5 ships that file); tiling ones don't read it
    start = {
        "sway": (".config/furros/keyboard-sway.conf", "exec fcitx5 -d --replace"),
        "hyprland": (".config/furros/keyboard-hypr.lua",
                     'hl.on("hyprland.start", function() hl.exec_cmd("fcitx5 -d --replace") end)'),
        "niri": (".config/niri/config.kdl", 'spawn-at-startup "fcitx5" "-d" "--replace"'),
        "i3": (".config/i3/config", "exec --no-startup-id fcitx5 -d --replace"),
        "bspwm": (".config/bspwm/bspwmrc", "fcitx5 -d --replace &"),
        "awesome": (".config/awesome/rc.lua", 'awful.spawn.once("fcitx5 -d --replace")'),
        "qtile": (".config/qtile/config.py",
                  "@hook.subscribe.startup_once\ndef furros_input_method():\n"
                  "    subprocess.Popen(\"fcitx5 -d --replace\", shell=True)"),
    }.get(de["id"])
    if start:
        f = MNT / "etc/skel" / start[0]
        if f.exists() or DRY:
            out(f"# input method autostart -> {f}")
            if not DRY:
                with f.open("a") as fh:
                    fh.write(f"\n# input method (FurrOS installer)\n{start[1]}\n" if not f.name.endswith(".lua")
                             else f"\n-- input method (FurrOS installer)\n{start[1]}\n")

def repair_deepin_lock_path():
    wrapper = MNT / "usr/bin/dde-lock"
    old_binary = "usr/libexec/deepin/dde-lock"
    new_binary = "usr/lib/deepin/dde-lock"
    candidate = MNT / new_binary
    if wrapper.is_symlink() or not wrapper.is_file() or (MNT / old_binary).exists():
        return
    if not candidate.is_file() or not os.access(candidate, os.X_OK):
        return
    old_line = f'REAL_BINARY="/{old_binary}"'
    if wrapper.read_bytes().splitlines().count(old_line.encode()) != 1:
        return
    # Arch deepin-session-shell 6.3.0-1 ships the binary in /usr/lib.
    # Keep the distribution's wrapper, including its authentication setup.
    run(["sed", "-i", f"s|^{old_line}$|REAL_BINARY=\"/{new_binary}\"|", "/usr/bin/dde-lock"],
        chroot=True, detail=True)


def desktop_setup(plan):
    step("desktop")
    de = catalog.desktop(plan["desktop"])
    progress(83, "Настраиваю {0}", de["name"])
    session = verify_desktop_session(de) if de["dm"] and not DRY else ""
    if de["id"] == "deepin" and not DRY:
        repair_deepin_lock_path()
    run(["systemctl", "--root", str(MNT), "disable", "sshd.service"])
    # "--vm": a VM, not a container; it prints "none" on real hardware, which is a non-empty string
    virt = "" if DRY else subprocess.run(["systemd-detect-virt", "--vm"], capture_output=True, text=True).stdout.strip()
    virt = "" if virt == "none" else virt
    config = planner.call("--desktop", dict(dm=de["dm"], desktop=de["id"], session=session,
                          default_session=de["session"], apps=plan.get("apps", []), virt=virt,
                          username=plan["username"], autologin=plan.get("autologin", False),
                          kdeconnect="kdeconnect" in de["packages"]))
    for service, required in config["units"]:
        run(["systemctl", "enable", service], chroot=True, check=required)
    for rule in config["rules"]:
        run(rule, chroot=True, check=False)
    run(["sed", "-i", "s/^ENABLED=.*/ENABLED=yes/", "/etc/ufw/ufw.conf"], chroot=True)
    run(["grep", "-qx", "ENABLED=yes", "/etc/ufw/ufw.conf"], chroot=True)

    if de["id"] == "sway" and (plan.get("_gpu") or {}).get("nvidia") in ("open", "legacy"):
        # sway refuses to start on the proprietary NVIDIA driver unless told --unsupported-gpu (sway(1)); the login
        # screen runs plain `sway` from PATH, where /usr/local/bin comes first. Only while that driver is loaded
        write("/usr/local/bin/sway",
              "#!/bin/sh\n# FurrOS: sway on the proprietary NVIDIA driver needs --unsupported-gpu (sway(1))\n"
              "if [ -d /sys/module/nvidia ]; then exec /usr/bin/sway --unsupported-gpu \"$@\"; fi\n"
              "exec /usr/bin/sway \"$@\"\n", mode=0o755)
    if virt and de["id"] in ("hyprland", "niri", "sway"):
        # VirtualBox/VMware GPUs can't hand EGL buffers to wlroots-style compositors: render apps in software.
        # Decided at every login, not here (the live system runs with nomodeset and can't see the virtual GPU):
        # QEMU / GNOME Boxes with virgl 3D keep the GPU (usr/lib/systemd/user-environment-generators/60-furros-vm-graphics)
        write("/etc/furros/vm-software-gl", f"{virt}\n")

    if plan.get("wallpaper_video") and not DRY:
        stem = wallpaper_player(de["id"])
        if subprocess.run(["arch-chroot", str(MNT), "pacman", "-Qq", stem],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
            warn("Проигрыватель живых обоев недоступен. Будет показан статический кадр.")

    for path, content in config["files"].items():
        write(path, content)
    if "/var/lib/sddm/state.conf" in config["files"]:
        run(["chown", "sddm:sddm", "/var/lib/sddm", "/var/lib/sddm/state.conf"], chroot=True, detail=True)
    if config["cosmic"]:
        configure_cosmic_autologin(plan["username"])
    if de["id"] == "gnome":
        run("dconf update", chroot=True, check=False)
    if de["dm"] is None:
        run(["systemctl", "set-default", "multi-user.target"], chroot=True)


def verify_desktop_session(desktop):
    directory = "xsessions" if desktop["x11"] else "wayland-sessions"
    session = f"/usr/share/{directory}/{desktop['session']}.desktop"
    try:
        entry = configparser.ConfigParser(interpolation=None)
        with (MNT / session.lstrip("/")).open(encoding="utf-8") as file:
            entry.read_file(file)
        command = shlex.split(entry.get("Desktop Entry", "Exec"))
        if not command:
            raise ValueError(f"{session}: missing Exec command")
        launchers = [command[0]]
        if try_exec := entry.get("Desktop Entry", "TryExec", fallback="").strip():
            launchers.append(try_exec)
        if desktop["id"] == "deepin":
            launchers.extend(["/usr/bin/dde-session", "/usr/bin/kwin_x11"])
        for launcher in dict.fromkeys(launchers):
            run(["sh", "-c", 'path=$(command -v -- "$1") && test -f "$path" && test -x "$path"', "sh", launcher],
                chroot=True, quiet=True)
    except (OSError, configparser.Error, ValueError, InstallError) as error:
        raise InstallError(T("Не удалось проверить графическую сессию {0}: {1}", desktop["name"], error)) from error
    out(f"Verified desktop session: {session}")
    return session


def configure_cosmic_autologin(username):
    config = "/etc/greetd/cosmic-greeter.toml"
    if DRY:
        out(f"# configure initial_session in {config}")
        return
    try:
        original = (MNT / config.lstrip("/")).read_text(encoding="utf-8")
        config_data = tomllib.loads(original)
        if "default_session" not in config_data or not (MNT / "usr/bin/start-cosmic").is_file():
            raise ValueError("COSMIC session or the default greeter is missing")
        initial = f'[initial_session]\ncommand = "/usr/bin/start-cosmic"\nuser = "{username}"\n'
        existing = re.compile(r"(?ms)^\[initial_session\][^\n]*\n.*?(?=^\[|\Z)")
        updated, count = existing.subn(initial + "\n", original)
        if not count:
            updated = original.rstrip() + "\n\n" + initial
        if tomllib.loads(updated).get("initial_session", {}).get("user") != username:
            raise ValueError("greetd configuration does not contain the selected user")
        write(config, updated)
    except (OSError, ValueError) as error:
        offer_skip("COSMIC", T("Не удалось настроить автовход: {0}", error))


def aur_download(command):
    """Retry downloads only. Never replay a package transaction or an integrity failure."""
    for attempt in range(1, DOWNLOAD_ATTEMPTS + 1):
        try:
            return run(command, chroot=True, detail=True)
        except InstallError as error:
            reason = str(error).lower()
            transient = ("could not resolve", "couldn't resolve", "timed out", "timeout",
                         "connection reset", "failed to connect", "couldn't connect", "early eof",
                         "http 5", "error: 5", "network is unreachable", "transfer closed",
                         "curl: (18)", "curl: (28)", "curl: (56)", "tls connection")
            if attempt == DOWNLOAD_ATTEMPTS or not any(marker in reason for marker in transient):
                raise
            out(f"AUR: {error} (retry {attempt}/{DOWNLOAD_ATTEMPTS - 1})")
            time.sleep(2 ** attempt)


def aur_build(bundle, user):
    name, commit, version = bundle["aur"]
    home = f"/var/tmp/{user}"
    folder = f"{home}/{name}"
    prefix = ["timeout", "--kill-after=10s", "900s", "runuser", "-u", user, "--",
              "env", "LC_ALL=C", "GIT_TERMINAL_PROMPT=0", f"HOME={home}"]
    # Fetch into a new repository. Never evaluate an unreviewed PKGBUILD from the branch tip.
    run([*prefix, "git", "init", "-q", folder], chroot=True, detail=True)
    git = [*prefix, "git", "-C", folder]
    aur_download([*git, "fetch", "--no-tags", f"https://aur.archlinux.org/{name}.git", "HEAD"])
    run([*git, "checkout", "--detach", commit], chroot=True, detail=True)
    # Dependencies come from the normal signed pacman transaction. No sudo access for makepkg.
    makepkg = [*prefix, "bash", "-c", 'cd "$1" && shift && exec makepkg "$@"', "build", folder]
    aur_download([*makepkg, "--verifysource", "--noconfirm"])
    run([*makepkg, "--noconfirm", "--nocheck"], chroot=True, detail=True)
    archive = f"{folder}/{name}-{version}-x86_64.pkg.tar.zst"
    target = MNT / archive.lstrip("/")
    if not DRY and (target.is_symlink() or not target.is_file()):
        raise InstallError(T("Не удалось собрать пакет: {0}", name))
    run(["pacman", "-U", "--noconfirm", "--needed", archive], chroot=True, detail=True)
    run(["pacman", "-Q", name], chroot=True, detail=True)
    run(["test", "-x", bundle["executable"]], chroot=True, detail=True)


def enable_zapret():
    config = MNT / "opt/zapret2/config"
    if not DRY:
        settings = config.read_text(encoding="utf-8")
        if "NFQWS2_ENABLE=0" in settings.splitlines():
            settings = re.sub(r"^NFQWS2_ENABLE=0$", "NFQWS2_ENABLE=1", settings, flags=re.MULTILINE)
            config.write_text(settings, encoding="utf-8")
        if "NFQWS2_ENABLE=1" not in settings.splitlines():
            raise InstallError("Invalid NFQWS2_ENABLE in /opt/zapret2/config")
    run(["systemctl", "enable", "zapret2.service"], chroot=True, detail=True)
    run(["systemctl", "is-enabled", "zapret2.service"], chroot=True, detail=True)


def bypass_setup(plan):
    bundles = [bundle for bundle in selected_app_bundles(plan) if bundle.get("aur")]
    if not bundles:
        return
    for bundle in bundles:
        user = "furbuild-" + os.urandom(6).hex()
        progress(88, "Собираю {0} из AUR", bundle["aur"][0])
        try:
            run(["useradd", "--system", "--create-home", "--home-dir", f"/var/tmp/{user}",
                 "--shell", "/usr/bin/nologin", user], chroot=True, detail=True)
            try:
                aur_build(bundle, user)
            finally:
                run(["userdel", "-r", user], chroot=True, detail=True)
        except InstallError as error:
            skip_app_bundle(plan, bundle, error)
            continue
        if bundle["id"] == "bypass-zapret2":
            try:
                enable_zapret()
            except (InstallError, OSError) as error:
                warn("Zapret2 установлен, но службу включить не удалось: {0}", error)


def extras(plan):
    step("extras")
    apps = plan.get("apps", [])
    u = plan["username"]
    if "aur" in apps:
        warn("Помощник AUR можно установить отдельно после первого входа.")
    # COSMIC's store pulls flatpak in on its own: without Flathub it would open empty
    if "flatpak" in apps or "gaming" in apps or (not plan.get("offline") and (MNT / "usr/bin/flatpak").is_file()):
        progress(88, "Подключаю Flathub")
        try:
            run(["timeout", "--kill-after=5s", "45s", "flatpak", "remote-add", "--if-not-exists", "flathub",
                 "https://dl.flathub.org/repo/flathub.flatpakrepo"], chroot=True)
        except InstallError as error:
            out(f"! Flathub: {error}")
            warn("Flathub не удалось подключить. Его можно добавить после первого входа.")
    if "gaming" in apps:
        progress(88, "Включаю игровой режим")
        # GameMode may raise game priority only for members of its group
        run(["usermod", "-aG", "gamemode", u], chroot=True, check=False)
        # while a game runs: higher CPU priority, best I/O priority, no screensaver
        write("/etc/gamemode.ini", "[general]\nrenice=10\nsoftrealtime=auto\nioprio=0\ninhibit_screensaver=1\n")
        warn("Bottles, Heroic и ProtonPlus можно установить из Flathub после первого входа.")
        # MangoHud overlay in FurrOS colours, right Shift+F12 shows/hides it
        write(f"/home/{u}/.config/MangoHud/MangoHud.conf",
              "legacy_layout=false\nfps\nframetime\ncpu_stats\ncpu_temp\ngpu_stats\ngpu_temp\nram\nvram\n"
              "position=top-left\nround_corners=8\nbackground_alpha=0.6\nbackground_color=1E1418\n"
              "text_color=FFF4EC\ngpu_color=7FF0F0\ncpu_color=FF8CBE\nfps_color_change\n"
              "toggle_hud=Shift_R+F12\n")
        run(["chown", "-R", f"{u}:{u}", f"/home/{u}/.config/MangoHud"], chroot=True, check=False)
        # ntsync: Wine/Proton use the kernel's NT sync primitives when the device exists (fewer stutters)
        write("/etc/modules-load.d/furros-ntsync.conf", "ntsync\n")
        write("/etc/udev/rules.d/80-furros-ntsync.rules", 'KERNEL=="ntsync", MODE="0666"\n')
    bypass_setup(plan)
    if "snapshots" in apps and plan.get("filesystem") == "btrfs":
        progress(89, "Настраиваю снимки Snapper")
        snapshot_dir = MNT / ".snapshots"
        run(["umount", str(snapshot_dir)])
        run(["rmdir", str(snapshot_dir)])
        run(["snapper", "--no-dbus", "-c", "root", "create-config", "/"], chroot=True)
        run(["btrfs", "subvolume", "delete", "/.snapshots"], chroot=True)
        run(["mount", "--mkdir", "-t", "btrfs", "-o", "noatime,compress=zstd:1,subvol=@snapshots",
             plan["_target"], str(snapshot_dir)])
        # keep a sane number of snapshots so they never fill the disk; let wheel users list them
        run(["snapper", "--no-dbus", "-c", "root", "set-config", "TIMELINE_LIMIT_HOURLY=5", "TIMELINE_LIMIT_DAILY=7",
             "TIMELINE_LIMIT_WEEKLY=2", "TIMELINE_LIMIT_MONTHLY=0", "TIMELINE_LIMIT_YEARLY=0", "NUMBER_LIMIT=10",
             "NUMBER_LIMIT_IMPORTANT=5", "ALLOW_GROUPS=wheel", "SYNC_ACL=yes"], chroot=True)
        units = ["snapper-timeline.timer", "snapper-cleanup.timer", "grub-btrfsd.service"]
        run(["systemctl", "enable", *units], chroot=True)
        # snapshots show up in the boot menu under a FurrOS submenu
        run(["sed", "-i", 's/^#\\?GRUB_BTRFS_SUBMENUNAME=.*/GRUB_BTRFS_SUBMENUNAME="FurrOS: снимки системы"/',
             "/etc/default/grub-btrfs/config"], chroot=True)
        # a snapshot booted from the menu gets a writable overlay (sd-volatile hook); the list shows only what
        # people need — when and what (the snapshot path and padding cut the description off in the theme).
        # remount-fs can't remount the overlay root and would mark every snapshot boot "degraded"
        if not DRY:
            with open(f"{MNT}/etc/default/grub-btrfs/config", "a") as f:
                f.write('\n# FurrOS\nGRUB_BTRFS_SNAPSHOT_KERNEL_PARAMETERS='
                        '"systemd.volatile=overlay systemd.mask=systemd-remount-fs.service"\n'
                        'GRUB_BTRFS_TITLE_FORMAT=("date" "type" "description")\n')


def bootloader(plan):
    step("boot")
    progress(92, "Ставлю загрузчик GRUB с темой FurrOS")
    encrypted = plan.get("encrypt", False)
    device = plan["_root_part"] if encrypted else plan["_target"]
    uuid = "DRYRUN" if DRY else run(["blkid", "-s", "UUID", "-o", "value", device]).strip()
    bios = not is_uefi() and not DRY
    shared = shared_esp(plan)
    protected = bool(plan.get("_keep_windows"))
    fallback = True
    windows_efi_uuid = None
    if protected:
        verify_installation_devices(plan)
        verify_windows_installation_source(plan)
        # Identify this exact ESP without mounting NTFS for os-prober.
        expected = device_info(plan["esp"])["maj:min"]
        esp = MNT / "boot/efi"
        mounted = run(["findmnt", "-nro", "MAJ:MIN", "--mountpoint", str(esp)], quiet=True).strip()
        if mounted != expected:
            raise InstallError("The EFI system partition changed before installing GRUB")
        loader = esp / "EFI/Microsoft/Boot/bootmgfw.efi"
        if loader.is_file() and loader.stat().st_size:
            windows_efi_uuid = run(["blkid", "-s", "UUID", "-o", "value", plan["esp"]], quiet=True).strip()
    if shared and not protected and not DRY:
        efi = MNT / "boot/efi/EFI"
        fallback = any(p.name.lower() == "bootx64.efi"
                       for d in (efi.iterdir() if efi.is_dir() else []) if d.name.lower() == "boot"
                       for p in d.iterdir())
    config = planner.call("--boot", dict(uuid=uuid, encrypt=encrypted, kernel=plan.get("kernel", "linux"),
                          shared=shared, inside=boot_in_root(plan), uefi=not bios, fallback_exists=fallback,
                          keep_windows=protected, windows_efi_uuid=windows_efi_uuid))
    run(["mkdir", "-p", str(MNT / "boot/grub/themes")])
    run(["cp", "-r", str(MNT / "usr/share/grub/themes/furros"), str(MNT / "boot/grub/themes")])
    write("/etc/default/grub", config["defaults"])
    if config.get("windows_menu"):
        write("/etc/grub.d/30_furros_windows", config["windows_menu"], mode=0o755)
    for command in config["efi"]:
        try:
            run(command, chroot=True)
        except InstallError as error:
            if "--removable" not in command:
                raise
            warn("Пропущено: {0} · {1}", "GRUB EFI/BOOT/BOOTX64.EFI", str(error))
    write("/etc/kernel/cmdline", config["cmdline"])
    limine = bios and (MNT / "usr/bin/furrboot-install").is_file()
    plan["_grub"] = not limine
    if limine:
        # PCs without UEFI: Limine in FurrOS colours (FurrBoot is a UEFI program). GRUB isn't installed there.
        progress(92, "Ставлю загрузчик Limine с темой FurrOS")
        esp = config["directory"]
        run(["furrboot-install", "--bios", plan["disk"], "--esp", esp], chroot=True)
    else:
        if bios:
            run(["grub-install", "--target=i386-pc", plan["disk"]], chroot=True)
        run(f"chmod 755 {MNT}/etc/grub.d/11_furros_safe_graphics {MNT}/etc/grub.d/45_furros_power 2>/dev/null; true", check=False)
        run(["grub-mkconfig", "-o", "/boot/grub/grub.cfg"], chroot=True)
    if snapshots_on(plan):
        # the "fresh install" snapshot comes last: with /boot inside the root it must already hold GRUB and its
        # config (a restore of it has to boot), and the temporary passwordless sudo must be gone from it.
        # ASCII on purpose: snapper stores other letters as XML entities and GRUB shows them as "&#x434;..."
        run(["snapper", "--no-dbus", "-c", "root", "create", "-c", "number", "--userdata", "important=yes",
             "-d", "FurrOS: fresh install"], chroot=True)
        if not limine:
            run(["grub-mkconfig", "-o", "/boot/grub/grub.cfg"], chroot=True)  # list the new snapshot in the menu
    if limine:
        run(["furrboot-update"], chroot=True, check=False)  # the new snapshot into Limine's menu
    elif protected:
        # FurrBoot can refresh its own EFI/BOOT/BOOTX64.EFI. Leave all fallback files alone.
        verify_windows_installation_source(plan)
    elif not bios:
        furrboot(plan)


def furrboot(plan):
    """UEFI: FurrBoot, the FurrOS boot menu, becomes the first boot entry; GRUB stays as the way back (its own
    "FurrOS" firmware entry and, on a whole disk, the fallback path \\EFI\\BOOT\\BOOTX64.EFI). Kernels are read
    from the FurrOS partition itself (Btrfs driver) or straight from a FAT /boot. Not used when /boot is a
    separate ext4 partition next to Windows (encrypted dual boot): the shared EFI partition has no room for
    kernel copies, so GRUB stays there."""
    if not DRY and not (MNT / "usr/bin/furrboot-install").exists():
        out("! furrboot: package not installed, GRUB stays the boot menu")
        return
    if plan.get("mode") == "alongside" and not boot_in_root(plan):
        out("furrboot: /boot is a separate ext4 partition next to Windows, GRUB stays the boot menu")
        return
    if plan.get("mode") == "manual" and (plan.get("encrypt") or plan.get("filesystem") != "btrfs"):
        # FurrBoot reads kernels from Btrfs or FAT only, and the shared ESP can be too small to hold copies.
        out("furrboot: own partitions with /boot on ext4, GRUB stays the boot menu")
        return
    if plan.get("mode") == "manual" and not DRY:
        if device_info(plan["root_part"])["pkname"] != device_info(plan["esp"])["pkname"]:
            out("furrboot: root and EFI are on different disks, GRUB stays the boot menu")
            return
    progress(96, "Ставлю загрузчик FurrBoot")
    esp = "/boot/efi" if (shared_esp(plan) or boot_in_root(plan)) else "/boot"
    # first the files and the menu, without a firmware entry: only a FurrBoot that has a menu becomes the default
    try:
        run(["furrboot-install", "--esp", esp, "--no-nvram"], chroot=True)
        entries = DRY or any((MNT / esp.lstrip("/") / "loader/entries").glob("furros*.conf"))
        if not entries:
            raise InstallError("furrboot: no menu entries were written")
        run(["furrboot-install", "--esp", esp], chroot=True)
    except InstallError as e:
        out(f"! furrboot: {e}; GRUB stays the boot menu")


def verify_target_files(plan):
    missing = planner.call("--verify-target", dict(kernel=plan.get("kernel", "linux"), grub=plan.get("_grub", True)))
    if missing:
        raise InstallError("Missing or empty installation files: " + ", ".join(missing))


def finish(plan):
    step("finish")
    progress(98, "Убираю за собой")
    verify_installed(plan.get("_base_packages", []), plan.get("_package_groups", {}))
    run(["pacman", "-Dk"], chroot=True, env={"LC_ALL": "C"}, detail=True, quiet=True)
    if not DRY:
        verify_target_files(plan)
        if plan.get("_furros_repo_installed"):
            enable_furros_repository()
        (MNT / "etc/sudoers.d/99-furros-install").unlink(missing_ok=True)
    run("sync")
    if not DRY:
        release_installation_resources(plan)
    progress(100, "Готово! Гав!")


STEPS = [capture_installation_devices, prepare, check_package_plan, prefetch_base_packages, release_previous_installation, partition,
         install_packages, copy_furros_files, nvidia_legacy_driver, broadcom_driver,
         configure, users, desktop_setup, extras,
         bootloader, finish]


def offline_package_targets(embedded=None):
    plan = {"desktop": catalog.OFFLINE_DESKTOP, "offline": True, "encrypt": True}
    packages = set(packages_for(plan)) | {"limine"}
    for method in catalog.INPUT_METHODS.values():
        packages.update([*method["fonts"], *method["fcitx5"], "fcitx5", "fcitx5-configtool",
                         "fcitx5-gtk", "fcitx5-qt"])
    archives = []
    if embedded is not None:
        if bundles_furrboot(embedded):
            archives.append(signed_archive(embedded, "furrboot"))
        if any(embedded.glob("nvidia-580xx-*.pkg.tar.zst")):
            archives.extend(signed_archive(embedded, name) for name in sorted(DRIVER_PACKAGES))
            packages.add("linux-headers")
    if archives:
        # Keep the package list on stdout and send command logging to stderr.
        with redirect_stdout(sys.stderr):
            packages.update(signed_dependencies(archives))
    return sorted(packages)


def main():
    global DRY, INTERACTIVE, LANG
    args = sys.argv[1:]
    worker = "--worker" in args
    if worker:
        args.remove("--worker")
    if "--dry-run" in args:
        DRY = True
        args.remove("--dry-run")
    if "--interactive" in args:
        INTERACTIVE = True
        args.remove("--interactive")
    if args == ["--gpu-notes"]:
        print(json.dumps(furros_hw.plan()["notes"]))
        return 0
    if args == ["--check-mirrors"]:
        from mirrors import check_connection
        return 0 if check_connection(Path("/etc/pacman.d/mirrorlist")) else 1
    if "--list-packages" in args:
        args.remove("--list-packages")
        plan = json.loads(Path(args[0]).read_text())
        print(" ".join(packages_for(plan)))
        return 0
    if args[:1] == ["--verify-desktop-templates"]:
        skeletons = Path(args[1])
        for desktop in catalog.TILING_CONFIGS:
            check_desktop_templates(skeletons / desktop, desktop)
        return 0
    if args[:1] in (["--list-offline-packages"], ["--verify-offline-packages"]):
        listing = args[0] == "--list-offline-packages"
        embedded = args[1:] if listing else args[2:]
        targets = offline_package_targets(Path(embedded[0]) if embedded else None)
        if listing:
            print("\n".join(targets))
            return 0
        repo = Path(args[1]).resolve(strict=True)
        with tempfile.TemporaryDirectory(prefix="furros-offline-check-") as directory:
            database = Path(directory)
            conf = local_package_config(database, repo, ("core", "extra"))
            pacman = ["pacman", "--config", str(conf), "--dbpath", str(database)]
            run([*pacman, "-Sy", "--noconfirm"], detail=True)
            verify_package_cache(pacman, targets, repo)
            run([*pacman, "-Sw", "--noconfirm", *targets], detail=True)
        return 0
    if not DRY and os.geteuid() != 0:
        out("@@E " + T("Установщику нужны права root"))
        return 1
    try:
        if INTERACTIVE or worker:
            plan = json.loads(sys.stdin.readline())
        else:
            plan = json.loads(Path(args[0]).read_text(encoding="utf-8")) if DRY and args else json.load(sys.stdin)
        if not planner.enabled():
            raise InstallError("Build furros-installer-backend before installing")
        validate_plan(plan)
        LANG = plan.get("ui_lang", "ru")
        with installation_lock(), tempfile.TemporaryDirectory(prefix="furros-install-") as directory:
            plan["_work"] = Path(directory)
            plan["_mounted_target"] = None
            plan["_crypt_open"] = False
            try:
                for fn in STEPS:
                    if worker:
                        out(f"@@READY {fn.__name__}")
                        if sys.stdin.readline().rstrip("\n") != f"run {fn.__name__}":
                            raise InstallError("Installer supervisor disconnected")
                    fn(plan)
                if worker:
                    out("@@COMPLETE")
            except (Exception, KeyboardInterrupt):
                if not DRY:
                    try:
                        release_installation_resources(plan)
                    except (InstallError, OSError) as error:
                        warn("Не удалось освободить ресурсы установки: {0}", str(error))
                raise
    except (InstallError, planner.PlanningError) as e:
        out(f"@@E {e}")
        return 2
    except Exception as e:  # noqa: BLE001
        out("@@E " + T("Неожиданная ошибка: {0}", repr(e)))
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main())
