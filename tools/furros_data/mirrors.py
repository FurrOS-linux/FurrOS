"""Rank HTTPS Arch mirrors for the legacy migration step."""

import os
import platform
import subprocess
from concurrent.futures import ThreadPoolExecutor, as_completed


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
