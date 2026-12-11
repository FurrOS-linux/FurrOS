"""Prioritize fast HTTPS package mirrors on the live system."""

import os
import platform
import re
import stat
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor, as_completed
from contextlib import suppress
from urllib.parse import urlsplit


SAMPLE_BYTES = 64 * 1024
PROBE_SECONDS = 4
PROBE_WORKERS = 16
SERVER_LINE = re.compile(r"\s*Server\s*=\s*(\S+)(?:\s*#.*)?\s*$")


def probe(server):
    arch = platform.machine().lower().replace("amd64", "x86_64")
    database = server.replace("$repo", "extra").replace("$arch", arch).rstrip("/") + "/extra.db"
    try:
        result = subprocess.run(
            ["curl", "-q", "--silent", "--fail", "--location", "--max-redirs", "2",
             "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "2",
             "--max-time", str(PROBE_SECONDS), "--range", f"0-{SAMPLE_BYTES - 1}",
             "--max-filesize", str(SAMPLE_BYTES), "--output", os.devnull,
             "--write-out", "%{http_code} %{size_download} %{time_total}", "--", database],
            capture_output=True, text=True, timeout=PROBE_SECONDS + 1,
        )
        if result.returncode:
            return None
        code, size, seconds = result.stdout.split()
        if code == "206" and int(size) == SAMPLE_BYTES:
            elapsed = float(seconds)
            return elapsed if elapsed > 0 else None
    except (OSError, subprocess.TimeoutExpired, ValueError):
        return None
    return None


def rank_mirrors(candidates, report=None):
    """Return mirrors that served the probe, fastest first."""
    candidates = list(dict.fromkeys(candidates))
    total = len(candidates)
    if not total:
        return []

    if report:
        report(0, total)
    results = {}
    with ThreadPoolExecutor(max_workers=PROBE_WORKERS) as executor:
        probes = {executor.submit(probe, server): server for server in candidates}
        for checked, future in enumerate(as_completed(probes), 1):
            elapsed = future.result()
            if elapsed is not None:
                results[probes[future]] = elapsed
            if report and (checked % PROBE_WORKERS == 0 or checked == total):
                report(checked, total)
    return sorted((server for server in candidates if server in results), key=results.__getitem__)


def prioritize_mirrorlist(mirrorlist, report=None):
    """Test every enabled HTTPS mirror and keep unresponsive entries as fallbacks."""
    try:
        path = mirrorlist.resolve(strict=True)
        original = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return 0

    lines = [(line, match[1] if (match := SERVER_LINE.fullmatch(line)) else None)
             for line in original.splitlines()]
    candidates = []
    for _, server in lines:
        if not server:
            continue
        try:
            url = urlsplit(server)
        except ValueError:
            continue
        if (url.scheme != "https" or not url.hostname or url.username is not None
                or url.query or url.fragment or "$repo" not in url.path):
            continue
        candidates.append(server)
    ranked = rank_mirrors(candidates, report)
    if not ranked:
        return 0
    if ranked == [server for _, server in lines if server][:len(ranked)]:
        return len(ranked)
    promoted = set(ranked)
    remainder = [line for line, server in lines if server not in promoted]
    updated = "\n".join([*(f"Server = {server}" for server in ranked), "", *remainder]) + "\n"
    return len(ranked) if replace_mirrorlist(path, original, updated) else 0


def deprioritize_mirrors(mirrorlist, failed_hosts):
    """Move failed mirrors behind the other enabled entries for the next download."""
    try:
        path = mirrorlist.resolve(strict=True)
        original = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return

    failed, remaining = [], []
    for line in original.splitlines(keepends=True):
        match = SERVER_LINE.fullmatch(line.rstrip("\r\n"))
        try:
            host = urlsplit(match[1]).hostname if match else None
        except ValueError:
            host = None
        (failed if host in failed_hosts else remaining).append(line)
    if not failed or not any(SERVER_LINE.fullmatch(line.rstrip("\r\n")) for line in remaining):
        return
    updated = "\n".join(line.rstrip("\r\n") for line in remaining + failed) + "\n"
    if original != updated:
        replace_mirrorlist(path, original, updated)


def replace_mirrorlist(path, original, updated):
    temp = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as output:
            temp = output.name
            output.write(updated)
        # A concurrent mirror refresh takes precedence over changes based on the old list.
        if path.read_text(encoding="utf-8") != original:
            return False
        os.chmod(temp, stat.S_IMODE(path.stat().st_mode))
        os.replace(temp, path)
    except (OSError, UnicodeError):
        return False
    finally:
        if temp is not None:
            with suppress(OSError):
                os.unlink(temp)
    return True
