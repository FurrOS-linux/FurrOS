"""Prioritize fast HTTPS package mirrors on the live system."""

import os
import platform
import random
import re
import stat
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from contextlib import suppress
from urllib.parse import quote, urlsplit


SAMPLE_BYTES = 64 * 1024
PROBE_SECONDS = 4
PROBE_WORKERS = 16
SERVER_LINE = re.compile(r"\s*Server\s*=\s*(\S+)(?:\s*#.*)?\s*$")


def probe(server, sample_bytes=SAMPLE_BYTES):
    arch = platform.machine().lower().replace("amd64", "x86_64")
    database = server.replace("$repo", "extra").replace("$arch", arch).rstrip("/") + "/extra.db"
    try:
        result = subprocess.run(
            ["curl", "-q", "--silent", "--fail", "--location", "--max-redirs", "2",
             "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "2",
             "--max-time", str(PROBE_SECONDS), "--range", f"0-{sample_bytes - 1}",
             "--max-filesize", str(sample_bytes), "--output", os.devnull,
             "--write-out", "%{http_code} %{size_download} %{time_total}", "--", database],
            capture_output=True, text=True, timeout=PROBE_SECONDS + 1,
        )
        if result.returncode:
            return None
        code, size, seconds = result.stdout.split()
        if code == "206" and int(size) == sample_bytes:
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


def mirror_candidates(original):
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
    return lines, list(dict.fromkeys(candidates))


def check_connection(mirrorlist):
    """Read-only check for the wizard. Never rewrite the live mirror list here."""
    try:
        _, servers = mirror_candidates(mirrorlist.read_text(encoding="utf-8"))
    except (OSError, UnicodeError):
        return False
    if not servers:
        return False
    # Include geographically distinct fallbacks even on long country-sorted lists.
    sample = servers[:2] + random.sample(servers[2:], min(6, len(servers[2:])))
    pool = ThreadPoolExecutor(max_workers=8)
    try:
        return any(f.result() is not None for f in as_completed(pool.submit(probe, s, 1024) for s in sample))
    finally:
        pool.shutdown(wait=False, cancel_futures=True)


def prioritize_mirrorlist(mirrorlist, report=None):
    """Test every enabled HTTPS mirror and keep unresponsive entries as fallbacks."""
    try:
        path = mirrorlist.resolve(strict=True)
        original = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return 0
    lines, candidates = mirror_candidates(original)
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


def unavailable_packages(packages, servers, report=None):
    """Check all pending archives with HTTP HEAD, retrying only failed URLs."""
    pending = dict(packages)
    deadline = time.monotonic() + 180
    max_mirrors = max((len(entries) for entries in servers.values()), default=0)
    for index in range(max_mirrors):
        if not pending or time.monotonic() >= deadline:
            break
        candidates = [
            (name, f"{servers[repo][index].rstrip('/')}/{quote(name)}", size)
            for name, (repo, size) in pending.items()
            if index < len(servers.get(repo, ()))
        ]
        for start in range(0, len(candidates), 96):
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return sorted(pending)
            chunk = candidates[start:start + 96]
            checked = available_package_urls(chunk, remaining)
            pending = {name: entry for name, entry in pending.items() if name not in checked}
            if report:
                report(len(packages) - len(pending), len(packages))
    return sorted(pending)


def available_package_urls(packages, timeout):
    command = [
        "curl", "-q", "--silent", "--parallel", "--parallel-max", "16", "--head", "--location",
        "--max-redirs", "2", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "3",
        "--max-time", "8", "--write-out", "%{urlnum} %{http_code} %header{content-length} %{content_type}\\n",
    ]
    for _, url, _ in packages:
        command.extend(["--output", os.devnull, "--url", url])
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=min(timeout, 55))
        output = result.stdout
    except subprocess.TimeoutExpired as error:
        output = (error.stdout or b"").decode("utf-8", "replace")
    except OSError:
        return set()

    available = set()
    for line in output.splitlines():
        # Empty Content-Length and Content-Type fields are meaningful.
        fields = line.split(" ", 3)
        if len(fields) != 4 or not fields[0].isdigit():
            continue
        index, status, length, content_type = fields
        if status != "200" or int(index) >= len(packages) or content_type.startswith("text/html"):
            continue
        name, _, size = packages[int(index)]
        if not length or (length.isdigit() and int(length) == size):
            available.add(name)
    return available
