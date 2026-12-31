#!/usr/bin/env python3
"""FurrOS achievements: little badges for first steps in Linux. Checked by Lapa in the tray (furros-lapa),
shown in FurrOS Control Center. Stored in ~/.local/share/furros/achievements.json as {id: unix time}.

Counters that existed before the first check (pacman runs during installation, old shell history) go into a
baseline, so only what the user does by themselves counts."""
import json
import tempfile
import os
import re
import time
from pathlib import Path

DATA = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "furros"
STORE = DATA / "achievements.json"
SCHOOL = DATA / "school.json"          # written by Lapa's School (furros-academy) on every save
PACMAN_LOG = Path("/var/log/pacman.log")
APT_HISTORY = Path("/var/log/apt/history.log")
APT_BASE = Path("/etc/debian_version").is_file()

# id, emoji, then (title, how to get it) in ru / en / pl / es / de
ACH = [
    ("hello", "🐾", {"ru": ("Привет, FurrOS!", "Первый вход в систему"),
                    "en": ("Hello, FurrOS!", "Log in for the first time"),
                    "pl": ("Cześć, FurrOS!", "Pierwsze logowanie"),
                    "es": ("¡Hola, FurrOS!", "Inicia sesión por primera vez"),
                    "de": ("Hallo, FurrOS!", "Melde dich zum ersten Mal an")}),
    ("update", "⟳", {"ru": ("Свежая шёрстка", "Обнови систему: furros-update"),
                    "en": ("Fresh fur", "Update the system: furros-update"),
                    "pl": ("Świeże futerko", "Zaktualizuj system: furros-update"),
                    "es": ("Pelaje nuevo", "Actualiza el sistema: furros-update"),
                    "de": ("Frisches Fell", "Aktualisiere das System: furros-update")}),
    ("install", "📦", {"ru": ("Своя миска", "Сам установи программу через pacman или yay"),
                      "en": ("My own bowl", "Install a program yourself with pacman or yay"),
                      "pl": ("Własna miska", "Sam zainstaluj program przez pacman lub yay"),
                      "es": ("Mi propio cuenco", "Instala un programa tú mismo con pacman o yay"),
                      "de": ("Mein eigener Napf", "Installiere selbst ein Programm mit pacman oder yay")}),
    ("terminal", "⌨", {"ru": ("Хвост в терминале", "100 команд в истории терминала"),
                      "en": ("Terminal tail", "100 commands in the terminal history"),
                      "pl": ("Ogon w terminalu", "100 poleceń w historii terminala"),
                      "es": ("Cola en la terminal", "100 comandos en el historial de la terminal"),
                      "de": ("Schwanz im Terminal", "100 Befehle im Terminalverlauf")}),
    ("school1", "🎓", {"ru": ("Первый урок", "Пройди главу уровня «Лапа»"),
                      "en": ("First lesson", "Finish a chapter in Lapa's level"),
                      "pl": ("Pierwsza lekcja", "Ukończ rozdział poziomu Łapy"),
                      "es": ("Primera lección", "Completa un capítulo del nivel de Lapa"),
                      "de": ("Erste Lektion", "Schließe ein Kapitel von Lapas Stufe ab")}),
    ("school_half", "📚", {"ru": ("Отличница Лапы", "Пройди половину глав уровня «Лапа»"),
                          "en": ("Lapa's top student", "Finish half the chapters in Lapa's level"),
                          "pl": ("Prymus Łapy", "Ukończ połowę rozdziałów poziomu Łapy"),
                          "es": ("Alumno estrella de Lapa", "Completa la mitad de los capítulos del nivel de Lapa"),
                          "de": ("Lapas Klassenbeste", "Schließe die Hälfte der Kapitel von Lapas Stufe ab")}),
    ("school_all", "🏆", {"ru": ("Хороший пёс", "Пройди все главы уровня «Лапа»"),
                         "en": ("Good dog", "Finish all chapters in Lapa's level"),
                         "pl": ("Dobry pies", "Ukończ wszystkie rozdziały poziomu Łapy"),
                         "es": ("Buen perro", "Completa todos los capítulos del nivel de Lapa"),
                         "de": ("Braver Hund", "Schließe alle Kapitel von Lapas Stufe ab")}),
    ("about", "🔍", {"ru": ("Любопытный нос", "Загляни в «О системе»"),
                    "en": ("Curious nose", "Peek into «About FurrOS»"),
                    "pl": ("Ciekawski nos", "Zajrzyj do «O systemie»"),
                    "es": ("Nariz curiosa", "Echa un vistazo a «Acerca de FurrOS»"),
                    "de": ("Neugierige Nase", "Wirf einen Blick in «Über FurrOS»")}),
    ("night", "🌙", {"ru": ("Ночная лапа", "Посиди за компьютером после 3 часов ночи"),
                    "en": ("Night paw", "Be at the computer after 3 a.m."),
                    "pl": ("Nocna łapa", "Siedź przy komputerze po 3 w nocy"),
                    "es": ("Pata nocturna", "Usa el ordenador después de las 3 de la madrugada"),
                    "de": ("Nachtpfote", "Sitze nach 3 Uhr nachts am Computer")}),
    ("week", "📅", {"ru": ("Неделя в стае", "Неделя с FurrOS"),
                   "en": ("A week in the pack", "A week with FurrOS"),
                   "pl": ("Tydzień w stadzie", "Tydzień z FurrOS"),
                   "es": ("Una semana en la manada", "Una semana con FurrOS"),
                   "de": ("Eine Woche im Rudel", "Eine Woche mit FurrOS")}),
]
LAPA_LESSONS = {"hello", "desktop", "files", "terminal", "sudo", "packages", "updates", "devices",
                "games", "look", "tiling", "security", "rescue", "final"}
LAPA_CHAPTERS = len(LAPA_LESSONS)


def load():
    try:
        d = json.loads(STORE.read_text())
        return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def save(d):
    DATA.mkdir(parents=True, exist_ok=True)
    import fcntl
    with (DATA / ".achievements.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        current = load()
        for key, value in current.items():
            if key != "_base":
                d.setdefault(key, value)
        fd, tmp = tempfile.mkstemp(dir=DATA, prefix=".achievements-")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as file:
                json.dump(d, file, ensure_ascii=False, indent=1)
            os.replace(tmp, STORE)
        finally:
            Path(tmp).unlink(missing_ok=True)


def _pacman_counts():
    """(full upgrades, package installs) in pacman.log: pacman -Syu / furros-update and pacman -S / yay -S."""
    up = inst = 0
    try:
        with PACMAN_LOG.open(errors="replace") as f:
            for line in f:
                m = re.search(r"\[PACMAN\] Running '(.*)'", line)
                if not m:
                    continue
                words = m.group(1).split()
                op = next((w for w in words[1:] if re.fullmatch(r"-S[a-zA-Z]*", w)), None)
                if not op:
                    continue
                if "u" in op:
                    up += 1
                elif "--asdeps" not in words and any(not w.startswith("-") for w in words[words.index(op) + 1:]):
                    inst += 1
    except OSError:
        pass
    return up, inst


def _apt_marks(uid):
    """Most recent completed interactive update and install for this account.

    APT rotates history.log. A simple line count would miss new installs after
    rotation, and system jobs or a different user's actions must not count.
    """
    updated = installed = 0
    transaction = {}
    try:
        with APT_HISTORY.open(encoding="utf-8", errors="replace") as log:
            for line in log:
                field, _, value = line.partition(": ")
                if field == "Start-Date":
                    transaction = {}
                elif field in ("Commandline", "Requested-By", "Error", "Install", "Upgrade"):
                    transaction[field] = value.strip()
                elif field == "End-Date":
                    record, transaction = transaction, {}
                    if "Error" in record or not record.get("Requested-By", "").endswith(f"({uid})"):
                        continue
                    stamp = re.sub(r"[-: ]", "", value.strip())
                    if not re.fullmatch(r"[0-9]{14}", stamp):
                        continue
                    args = record.get("Commandline", "").split()
                    if not args or Path(args[0]).name not in ("apt", "apt-get"):
                        continue
                    if "install" in args and "Install" in record:
                        installed = max(installed, int(stamp))
                    elif "Upgrade" in record and {"upgrade", "full-upgrade", "dist-upgrade"}.intersection(args):
                        updated = max(updated, int(stamp))
    except OSError:
        pass
    return updated, installed


def _history_len():
    n = 0
    for name in (".bash_history", ".zsh_history", ".local/share/fish/fish_history"):
        try:
            text = (Path.home() / name).read_text(errors="replace")
        except OSError:
            continue
        n += text.count("- cmd:") if name.endswith("fish_history") else len(text.splitlines())
    return n


def _school_done():
    try:
        st = json.loads(SCHOOL.read_text())
        done = st.get("done") or {}
        return sum(1 for lesson in LAPA_LESSONS if done.get(lesson))
    except (OSError, ValueError, AttributeError):
        return 0


def unlock(aid, d=None):
    """Mark one achievement as earned (e.g. furros-about calls this for "about"). True if it is new."""
    d = load() if d is None else d
    if aid in d:
        return False
    d[aid] = int(time.time())
    save(d)
    return True


def check():
    """Look at the system, save what's newly earned and return those ids."""
    d = load()
    now = time.time()
    base = d.get("_base")
    reset_baseline = not isinstance(base, dict) or not all(
        isinstance(base.get(key), int) for key in ("up", "inst", "hist")
    )
    if reset_baseline or "update" not in d or "install" not in d:
        up, inst = _apt_marks(os.getuid()) if APT_BASE else _pacman_counts()
    else:
        up, inst = base["up"], base["inst"]
    hist = _history_len() if reset_baseline or "terminal" not in d else base["hist"]
    if reset_baseline:
        base = d["_base"] = {"up": up, "inst": inst, "hist": hist, "since": int(now)}
    # Older Ubuntu editions used pacman counters. Keep earned badges, the
    # original first login date and terminal progress when changing the source.
    new_apt_baseline = APT_BASE and not base.get("apt")
    if new_apt_baseline:
        base.update(apt=True, up=up, inst=inst)
    new = []

    def give(aid, cond):
        if cond and aid not in d:
            d[aid] = int(now)
            new.append(aid)

    give("hello", True)
    give("update", up > base["up"])
    give("install", inst > base["inst"])
    give("terminal", hist >= base["hist"] + 100)
    if any(badge not in d for badge in ("school1", "school_half", "school_all")):
        done = _school_done()
        give("school1", done >= 1)
        give("school_half", done >= LAPA_CHAPTERS // 2)
        give("school_all", done >= LAPA_CHAPTERS)
    give("night", 3 <= time.localtime(now).tm_hour < 5)
    give("week", now - base.get("since", now) >= 7 * 86400)
    if reset_baseline or new_apt_baseline or new:
        save(d)
    return new


def text(aid, lang):
    for a, emoji, t in ACH:
        if a == aid:
            title, how = t.get(lang, t["en"])
            if APT_BASE and aid == "install":
                how = {
                    "ru": "Установи программу через APT",
                    "en": "Install an application with APT",
                    "pl": "Zainstaluj program za pomocą APT",
                    "es": "Instala un programa con APT",
                    "de": "Installiere ein Programm mit APT",
                }.get(lang, "Install an application with APT")
            return emoji, title, how
    return "🐾", aid, ""
