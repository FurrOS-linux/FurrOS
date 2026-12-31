#!/usr/bin/python3 -I
"""One-time FurrOS Arch recovery for Xorg 26.1.0-4 and the NVIDIA 580.196.11 DDX."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

PACMAN = "/usr/bin/pacman"
DRIVER = "nvidia-580xx-utils"
AFFECTED = {
    DRIVER: "580.196.11-1",
    "xorg-server": "26.1.0-4",
    "xorg-server-common": "26.1.0-4",
    "xf86-input-libinput": "1.5.0-3",
}
# Pin both the packages and detached signatures from the Arch Linux Archive.
# Installation additionally uses the system's normal pacman trust policy.
ARCHIVE = {
    "xorg-server": (
        "21.1.26-1",
        "c8d70926b7de62507a655fa197a11510139af78823c0273edb6cd63808bd843b",
        "13d91d07909fb1d1e0364fe6b86d78c8caee9f279ca6ebb922dd25be213a3078",
    ),
    "xorg-server-common": (
        "21.1.26-1",
        "e6190e8f67709bfb1aca5a21440c9bdce8e8fc887489c0933298b202a863cfe4",
        "366cb92c590c3e9f00eda29171c1435b6401dd16016d06970cb18d546f6b01d6",
    ),
    "xf86-input-libinput": (
        "1.5.0-1",
        "48fc49baba870d66eb88ef59cd333287841079bc738ab61f6469265928e635fe",
        "0b1ae296660bfc4399ae44f56d3834b37d72ae218b50a12d8e9437d31fdbcd9f",
    ),
}
RESTORED = {DRIVER: AFFECTED[DRIVER], **{name: data[0] for name, data in ARCHIVE.items()}}
CACHE = Path("/var/cache/pacman/pkg")
ARCH = "https://archive.archlinux.org/packages/x"
ENV = dict(os.environ, LC_ALL="C", PATH="/usr/bin:/bin")


# Keep the repair helper usable from a text console without GUI resources.
LANGUAGES = ("ru", "en", "pl", "es", "de")
MESSAGES = {
    "temporary": (
        "Временная система. Сохрани файлы отдельно, выбери обычный пункт FurrOS в меню загрузки и проверь версии заново.",
        "Temporary snapshot or live system. Save your files elsewhere, boot the regular FurrOS entry and check again.",
        "Migawka tymczasowa lub system Live. Zapisz pliki w innym miejscu, wybierz zwykły wpis FurrOS i sprawdź wersje ponownie.",
        "Estás en una instantánea temporal o en el sistema en vivo. Guarda los archivos en otro lugar, arranca la entrada normal de FurrOS y vuelve a comprobar las versiones.",
        "Temporärer Snapshot oder Live-System. Sichere deine Dateien separat, starte den normalen FurrOS-Eintrag und prüfe die Versionen erneut.",
    ),
    "writable": (
        "Проверь, что корень системы доступен для записи.",
        "Check that the root filesystem is writable.",
        "Sprawdź, czy można zapisywać na głównym systemie plików.",
        "Comprueba que se pueda escribir en el sistema de archivos raíz.",
        "Prüfe, ob das Root-Dateisystem beschreibbar ist.",
    ),
    "live": (
        "Загрузи установленную систему.",
        "Boot the installed system.",
        "Uruchom zainstalowany system.",
        "Arranca el sistema instalado.",
        "Starte das installierte System.",
    ),
    "scope": (
        "Только для FurrOS 4.6 и 4.7 на Arch x86_64.",
        "Only for FurrOS 4.6 and 4.7 on Arch x86_64.",
        "Tylko dla FurrOS 4.6 i 4.7 na Arch x86_64.",
        "Solo para FurrOS 4.6 y 4.7 en Arch x86_64.",
        "Nur für FurrOS 4.6 und 4.7 auf Arch x86_64.",
    ),
    "trust": (
        "Проверь LocalFileSigLevel и доверие к ключам Arch.",
        "Check LocalFileSigLevel and Arch key trust.",
        "Sprawdź LocalFileSigLevel i zaufanie do kluczy Arch.",
        "Revisa LocalFileSigLevel y la confianza en las claves de Arch.",
        "Prüfe LocalFileSigLevel und die Vertrauensstufe der Arch-Schlüssel.",
    ),
    "checksum": (
        "SHA-256 не совпадает. Остановка",
        "SHA-256 mismatch. Stopped",
        "Suma SHA-256 się nie zgadza. Przerwano",
        "SHA-256 no coincide. Operación detenida",
        "SHA-256 stimmt nicht überein. Abbruch",
    ),
    "plan": (
        "pacman предложил другой набор пакетов. Остановка.",
        "pacman proposed a different package set. Stopped.",
        "pacman zaproponował inny zestaw pakietów. Przerwano.",
        "pacman propuso otro conjunto de paquetes. Operación detenida.",
        "pacman hat andere Pakete vorgeschlagen. Abbruch.",
    ),
    "check": (
        "Проверка без изменений",
        "Check without making changes",
        "Sprawdź bez wprowadzania zmian",
        "Comprobar sin hacer cambios",
        "Ohne Änderungen prüfen",
    ),
    "recover": (
        "Восстановление из текстовой консоли",
        "Repair from a text console",
        "Napraw z konsoli tekstowej",
        "Reparar desde una consola de texto",
        "In einer Textkonsole reparieren",
    ),
    "syntax": (
        "Допустим только параметр --check.",
        "The only supported option is --check.",
        "Dostępna jest tylko opcja --check.",
        "La única opción disponible es --check.",
        "Nur die Option --check wird unterstützt.",
    ),
    "ok": (
        "Уже установлена совместимая версия Xorg. Изменений нет.",
        "A compatible version of Xorg is already installed. No changes made.",
        "Zgodna wersja Xorg jest już zainstalowana. Bez zmian.",
        "Ya hay una versión compatible de Xorg instalada. Sin cambios.",
        "Eine passende Xorg-Version ist bereits installiert. Keine Änderungen.",
    ),
    "unknown": (
        "Эта комбинация пакетов не совпадает с проверенной. Откат не выполняется.",
        "The installed versions differ from the tested set. No rollback performed.",
        "Zainstalowane wersje różnią się od przetestowanego zestawu. Bez przywracania.",
        "Las versiones instaladas difieren del conjunto probado. No se restaurará nada.",
        "Die installierten Versionen weichen vom getesteten Stand ab. Kein Rollback.",
    ),
    "abi": (
        "Xorg 26.1.0-4 несовместим с драйвером X11 NVIDIA 580.196.11-1.",
        "Xorg 26.1.0-4 is incompatible with NVIDIA X11 driver 580.196.11-1.",
        "Xorg 26.1.0-4 nie jest zgodny ze sterownikiem NVIDIA X11 580.196.11-1.",
        "Xorg 26.1.0-4 es incompatible con el controlador NVIDIA X11 580.196.11-1.",
        "Xorg 26.1.0-4 ist mit dem NVIDIA-X11-Treiber 580.196.11-1 inkompatibel.",
    ),
    "tty": (
        "Войди в текстовой консоли (Ctrl+Alt+F4) как обычный пользователь, без sudo.",
        "Log in on a text console (Ctrl+Alt+F4) as a regular user without sudo.",
        "Zaloguj się w konsoli tekstowej (Ctrl+Alt+F4) jako zwykły użytkownik bez sudo.",
        "Inicia sesión en una consola de texto (Ctrl+Alt+F4) como usuario normal sin sudo.",
        "Melde dich als normaler Benutzer ohne sudo an einer Textkonsole (Ctrl+Alt+F4) an.",
    ),
    "warning": (
        "Временная мера для возврата графического входа. Будут проверены подписи Arch.\nСохрани работу. При предложении удалить другие пакеты откажись.",
        "Temporary repair for graphical login. Arch signatures will be verified.\nSave your work. Decline any request to remove other packages.",
        "Tymczasowa naprawa logowania graficznego. Podpisy Arch zostaną sprawdzone.\nZapisz pracę. Nie zgadzaj się na usunięcie innych pakietów.",
        "Reparación temporal del inicio de sesión gráfico. Se verificarán las firmas de Arch.\nGuarda tu trabajo. Rechaza cualquier propuesta de eliminar otros paquetes.",
        "Vorübergehende Reparatur der grafischen Anmeldung. Arch-Signaturen werden geprüft.\nSpeichere deine Arbeit. Lehne das Entfernen anderer Pakete ab.",
    ),
    "prompt": (
        "Подготовить три пакета из кэша или архива Arch?",
        "Prepare three packages from the cache or the Arch archive?",
        "Przygotować trzy pakiety z pamięci podręcznej lub archiwum Arch?",
        "¿Preparar tres paquetes de la caché o del archivo de Arch?",
        "Drei Pakete aus dem Cache oder dem Arch-Archiv vorbereiten?",
    ),
    "cancel": (
        "Отменено.",
        "Cancelled.",
        "Anulowano.",
        "Operación cancelada.",
        "Abgebrochen.",
    ),
    "changed": (
        "Набор пакетов изменился. Проверь версии снова.",
        "The package set changed. Check the versions again.",
        "Zestaw pakietów się zmienił. Sprawdź wersje ponownie.",
        "El conjunto de paquetes ha cambiado. Vuelve a comprobar las versiones.",
        "Die Paketauswahl hat sich geändert. Prüfe die Versionen erneut.",
    ),
    "incomplete": (
        "Проверь вывод pacman. Откат не подтверждён.",
        "Check the pacman output. The rollback could not be verified.",
        "Sprawdź komunikaty pacmana. Nie udało się potwierdzić przywrócenia.",
        "Revisa la salida de pacman. No se pudo confirmar la restauración.",
        "Prüfe die Ausgabe von pacman. Das Rollback konnte nicht bestätigt werden.",
    ),
    "done": (
        "Пакеты проверены. Если используется SDDM и нет открытых графических сеансов, выполни",
        "Packages verified. If you use SDDM and no graphical sessions are open, run",
        "Pakiety sprawdzone. Jeśli używasz SDDM i nie ma otwartych sesji graficznych, wykonaj",
        "Paquetes verificados. Si usas SDDM y no hay sesiones gráficas abiertas, ejecuta",
        "Pakete geprüft. Falls du SDDM verwendest und keine grafische Sitzung geöffnet ist, führe diesen Befehl aus",
    ),
    "advice": (
        "Устанавливай обновление Xorg вместе с подходящим драйвером. Автозапуск и настройки сохранены.",
        "Update Xorg together with a compatible driver. Startup and settings are unchanged.",
        "Aktualizuj Xorg razem ze zgodnym sterownikiem. Autostart i ustawienia pozostają bez zmian.",
        "Actualiza Xorg junto con un controlador compatible. El inicio automático y los ajustes se conservan.",
        "Aktualisiere Xorg zusammen mit einem kompatiblen Treiber. Autostart und Einstellungen bleiben unverändert.",
    ),
}


def message(key):
    locale = os.environ.get("LC_ALL") or os.environ.get("LC_MESSAGES") or os.environ.get("LANG", "")
    lang = locale.split(".", 1)[0].split("_", 1)[0].lower()
    return MESSAGES[key][LANGUAGES.index(lang if lang in LANGUAGES else "en")]


def read(*args):
    return subprocess.check_output(args, env=ENV, stdin=subprocess.DEVNULL,
                                   text=True, timeout=60).strip()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def persistent(cmdline, fs, options):
    require("systemd.volatile=overlay" not in cmdline.split()
            and fs not in ("overlay", "tmpfs", "ramfs", "squashfs", "erofs", "aufs"),
            message("temporary"))
    require(fs and "rw" in options.split(","), message("writable"))


def system():
    persistent(Path("/proc/cmdline").read_text(), read("/usr/bin/findmnt", "-nro", "FSTYPE", "/"),
               read("/usr/bin/findmnt", "-nro", "OPTIONS", "/"))
    require(not Path("/run/archiso").exists(), message("live"))
    release = Path("/usr/share/furros/build-version").read_text().strip()
    require(release in {"1.0-beta.4.6", "1.0-beta.4.7", "1.0-beta.4.7-rc2", "1.0-beta5"} and os.uname().machine == "x86_64"
            and Path(PACMAN).is_file(), message("scope"))
    print("FurrOS", release, "·", os.uname().release)


def installed():
    rows = read(PACMAN, "-Q").splitlines()
    return {name: version for name, _, version in (line.partition(" ") for line in rows)
            if name in AFFECTED}


def check_policy():
    values = (read("/usr/bin/pacman-conf", "LocalFileSigLevel")
              or read("/usr/bin/pacman-conf", "SigLevel")).split()
    require("PackageTrustedOnly" in values and "PackageTrustAll" not in values
            and ("PackageRequired" in values or "PackageOptional" in values)
            and "PackageNever" not in values, message("trust"))


def matches(path, digest):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 8 * 1024 * 1024:
        return False
    return hashlib.sha256(path.read_bytes()).hexdigest() == digest


def obtain(folder, name, filename, digest):
    output = folder / filename
    cached = CACHE / filename
    if matches(cached, digest):
        output.write_bytes(cached.read_bytes())
    else:
        subprocess.run(["/usr/bin/curl", "-q", "--fail", "--silent", "--show-error",
                        "--location", "--proto", "=https", "--proto-redir", "=https",
                        "--connect-timeout", "15", "--max-time", "120", "--max-filesize", "8388608",
                        "--output", str(output), f"{ARCH}/{name}/{filename}"],
                       env=ENV, check=True, timeout=125)
    require(matches(output, digest), message("checksum") + " · " + filename)
    return output


def prepare(folder):
    # Arch can ship a concatenation of armored certificates. gpgv needs a binary keyring.
    keys = Path("/usr/share/pacman/keyrings/archlinux.gpg")
    with keys.open("rb") as stream:
        armored = stream.read(80).lstrip().startswith(b"-----BEGIN PGP PUBLIC KEY BLOCK-----")
    if armored:
        ring = folder / "archlinux.gpg"
        subprocess.run(["/usr/bin/gpg", "--no-options", "--batch", "--homedir", str(folder),
                        "--dearmor", "--output", str(ring), str(keys)],
                       env=ENV, check=True, timeout=30)
        keys = ring
    paths = []
    for name, (version, sha, sig_sha) in ARCHIVE.items():
        filename = f"{name}-{version}-x86_64.pkg.tar.zst"
        path = obtain(folder, name, filename, sha)
        sig = obtain(folder, name, filename + ".sig", sig_sha)
        subprocess.run(["/usr/bin/gpgv", "--homedir", str(folder), "--keyring",
                        str(keys), str(sig), str(path)],
                       env=ENV, check=True, timeout=30)
        paths.append(str(path))
    plan = read(PACMAN, "-Up", "--noconfirm", "--print-format", "%n %v", "--", *paths)
    wanted = {f"{p} {RESTORED[p]}" for p in ARCHIVE}
    require(len(plan.splitlines()) == len(wanted) and set(plan.splitlines()) == wanted,
            message("plan"))
    return paths


def main(args):
    if args in (["--help"], ["-h"]):
        print("furros-drivers --repair-x11 [--check]")
        print(message("check"), "· furros-drivers --repair-x11 --check")
        print(message("recover"), "· furros-drivers --repair-x11")
        return 0
    require(args in ([], ["--check"]), message("syntax"))
    system()
    versions = installed()
    if versions == RESTORED:
        print(message("ok"))
        return 0
    for name, version in versions.items():
        print(name, version)
    require(versions == AFFECTED,
            message("unknown"))
    check_policy()
    print(message("abi"))
    for name in ARCHIVE:
        print(f"  {name}  {versions[name]} -> {RESTORED[name]}")
    if args == ["--check"]:
        return 0
    require(os.geteuid() != 0 and sys.stdin.isatty() and sys.stdout.isatty()
            and not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")),
            message("tty"))
    print(message("warning"))
    if input(message("prompt") + " [y/N] ").strip().lower() not in ("y", "yes", "д", "да"):
        print(message("cancel"))
        return 0
    with tempfile.TemporaryDirectory(prefix="furros-x11-", dir="/var/tmp") as tmp:
        paths = prepare(Path(tmp))
        require(installed() == versions, message("changed"))
        check_policy()
        subprocess.run(["/usr/bin/sudo", "--", PACMAN, "-U", "--", *paths], check=True)
    require(installed() == RESTORED, message("incomplete"))
    read(PACMAN, "-Dk")
    print(message("done"))
    print("sudo systemctl restart sddm")
    print(message("advice"))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, EOFError, subprocess.SubprocessError) as error:
        sys.exit(f"FurrOS X11 · {error}")
