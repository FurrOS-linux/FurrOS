"""Rank HTTPS Arch mirrors for the legacy migration step."""

import os
import platform
import subprocess
from concurrent.futures import ThreadPoolExecutor, as_completed
from email.utils import parsedate_to_datetime


SAMPLE_BYTES = 64 * 1024
PROBE_SECONDS = 4
PROBE_WORKERS = 16


def probe(server):
    arch = platform.machine().lower().replace("amd64", "x86_64")
    database = server.replace("$repo", "extra").replace("$arch", arch).rstrip("/") + "/extra.db"
    try:
        result = subprocess.run(
            ["curl", "-q", "--silent", "--fail", "--location", "--max-redirs", "2",
             "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "2",
             "--max-time", str(PROBE_SECONDS), "--range", f"0-{SAMPLE_BYTES - 1}",
             "--max-filesize", str(SAMPLE_BYTES), "--output", os.devnull,
             "--write-out", "%{http_code} %{size_download} %{time_total} %header{last-modified}", "--", database],
            capture_output=True, text=True, timeout=PROBE_SECONDS + 1,
        )
        if result.returncode:
            return None
        code, size, seconds, *date = result.stdout.split(maxsplit=3)
        if code != "206" or int(size) != SAMPLE_BYTES or not 0 < float(seconds) <= PROBE_SECONDS:
            return None
    except (OSError, subprocess.TimeoutExpired, ValueError):
        return None
    # A fast but lagging extra.db may point at packages already removed from
    # the other mirrors. This is only a ranking hint, never a trust decision.
    modified = 0
    if date:
        try:
            stamp = parsedate_to_datetime(date[0].strip())
            if stamp.tzinfo is not None:
                modified = int(stamp.timestamp())
        except (ValueError, TypeError, OverflowError, OSError):
            pass
    return -modified, float(seconds)


def rank_mirrors(candidates, report=None):
    """Prefer the most recent database, then the fastest response for that revision."""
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
            score = future.result()
            if score is not None:
                results[probes[future]] = score
            if report and (checked % PROBE_WORKERS == 0 or checked == total):
                report(checked, total)
    return sorted((server for server in candidates if server in results), key=results.__getitem__)
