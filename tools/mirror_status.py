"""Check published ISO byte ranges against samples from verified images."""
import argparse
import concurrent.futures
import datetime
import hashlib
import html
import http.client
import json
import os
from pathlib import Path
import re
import urllib.request

HOSTS = ("furros.xyz", "furros.ru", "furros.online")
SAMPLE_SIZE = 4096
DIRECT = urllib.request.build_opener(urllib.request.ProxyHandler({}))
IMAGES = {
    "4.3.2.1 · Arch Lite": ("4.3.2.1-r4", "furros-1.0-beta.4.3.2.1-r4b", 2445475840),
    "4.3.2.1 · Arch Offline": ("4.3.2.1-r4", "furros-offline-1.0-beta.4.3.2.1-r4b", 4865916928),
}


# Samples from the published ISO files after verifying their complete SHA-256.
# Refresh these values when publishing replacement images.
SAMPLES = {
    "furros-1.0-beta.4.3.2.1-r4b": (
        (32768, "426c08f1e2b860a3f0b2d6e363bf0154f6c0d5dd0b1ab72b568671ba8f101e36"),
        (815158613, "bad508d70e1d10b54aee01313cdb9c387a25ee031304c2381a91c03edbfb3fce"),
        (1630317226, "a1c6d477eabb70efb47fe9ab50e50abb8f937148c66f50569f6fa41313015d1f"),
    ),
    "furros-offline-1.0-beta.4.3.2.1-r4b": (
        (32768, "e35f5c683d6ebe25e4a0897d8db596e09d4dc44fb4059b4148b567926e68b7a1"),
        (1621972309, "7e5f3e0589f021756d8b05545a43092e44b7f6ae6cf54d4f248a45b3cedf4e31"),
        (3243944618, "7b9b186668055c79381599c40606c26ba71730004e6a67172e226b5c9ab2865a"),
    ),
}


def check_range(url, size, offset, expected):
    end = offset + SAMPLE_SIZE - 1
    request = urllib.request.Request(url, headers={
        "User-Agent": "furros-downloader/1.0",
        "Range": f"bytes={offset}-{end}",
        "Accept-Encoding": "identity",
    })
    try:
        with DIRECT.open(request, timeout=6) as response:
            if response.geturl() != url or response.headers.get("Content-Encoding", "identity") != "identity":
                return "bad"
            if response.status == 200 and response.headers.get("Content-Length") == str(size):
                return "full"
            if response.status != 206 or response.headers.get("Content-Range") != f"bytes {offset}-{end}/{size}":
                return "bad"
            body = response.read(SAMPLE_SIZE + 1)
            if len(body) != SAMPLE_SIZE:
                return "bad"
            return "ok" if hashlib.sha256(body).hexdigest() == expected else "mismatch"
    except (OSError, ValueError, http.client.HTTPException):
        return "bad"


def preview_images(path):
    """Use only the manifest staged for this candidate, never discover a build by URL."""
    pins = json.loads(path.read_bytes())
    tag = pins.get("tag")
    if not isinstance(tag, str) or not re.fullmatch(r"v1\.0-beta\.4\.6-rc[1-9][0-9]{0,3}", tag):
        raise ValueError("Expected a FurrOS 4.6 candidate tag")
    version = tag.removeprefix("v1.0-beta.")
    images, samples = {}, {}
    for prefix, edition in (("furros-ubuntu", "Ubuntu"), ("furros", "Arch Lite"),
                            ("furros-offline", "Arch Offline")):
        name = f"{prefix}-1.0-beta.4.6"
        row = pins.get(name + "-x86_64.iso", {})
        size = row.get("length")
        ranges = row.get("samples")
        if (type(size) is not int or size < 1024**3 or not isinstance(ranges, list) or len(ranges) != 3
                or not all(isinstance(item, list) and len(item) == 2 and type(item[0]) is int
                           and 0 <= item[0] <= size - SAMPLE_SIZE and isinstance(item[1], str)
                           and re.fullmatch(r"[a-f0-9]{64}", item[1]) for item in ranges)
                or any(right[0] < left[0] + SAMPLE_SIZE for left, right in zip(ranges, ranges[1:]))):
            raise ValueError(f"Invalid verified samples for {name}")
        images[f"{version} · {edition}"] = (version, name, size)
        samples[name] = ranges
    return images, samples


def probe(pair, images=IMAGES, samples=SAMPLES):
    host, label = pair
    version, name, size = images[label]
    url = f"https://{host}/downloads/releases/v1.0-beta.{version}/{name}-x86_64.iso"
    for offset, digest in samples[name]:
        state = check_range(url, size, offset, digest)
        if state != "ok":
            return state
    return "ok"


def main(folder, preview=None):
    images, samples = IMAGES.copy(), SAMPLES.copy()
    if preview:
        additional, ranges = preview_images(preview)
        images.update(additional)
        samples.update(ranges)
    pairs = [(host, label) for label in images for host in HOSTS]
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        results = dict(zip(pairs, pool.map(lambda pair: probe(pair, images, samples), pairs)))
    when = datetime.datetime.now(datetime.timezone.utc)
    state = {"ok": "Проверка пройдена", "full": "Только целиком", "bad": "Ошибка", "mismatch": "Содержимое отличается"}
    rows = ""
    for label in images:
        rows += "<tr><th>" + html.escape(label) + "</th>"
        for host in HOSTS:
            value = results[host, label]
            rows += f'<td class="{value}">{state[value]}</td>'
        rows += "</tr>"
    header = "".join(f"<th>{host}</th>" for host in HOSTS)
    page = """<!doctype html><html lang="ru"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="refresh" content="300"><title>Зеркала FurrOS</title>
<style>body{background:#21151e;color:#ffeef4;font:16px/1.6 system-ui;margin:7vh auto;padding:0 5%;max-width:950px}
h1{font-size:clamp(28px,5vw,44px);margin:0}section{overflow:auto}table{width:100%;border-spacing:0;text-align:left;background:#30202b;border-radius:16px}
td,th{padding:16px;border-bottom:1px solid #55384a;white-space:nowrap}p{color:#d7c3d0}.ok{color:#84f2df}.bad,.mismatch{color:#ff92aa}.full{color:#ffdb93}</style>
<h1>Зеркала FurrOS</h1>""" + f"""
<p id="time">Последняя проверка {when:%d.%m.%Y %H:%M} UTC · интервал 5 минут</p>
<section><table><thead><tr><th>Образ</th>{header}</tr></thead><tbody>{rows}</tbody></table></section>
<p>Сверяем размер ISO и SHA-256 трёх участков по 4 КиБ с эталонным образом.
«Только целиком» означает, что зеркало проигнорировало запрос части файла.
Полный SHA-256 сверяет загрузчик после скачивания.</p>
<script>if(Date.now() - {int(when.timestamp()*1000)} > 720000) document.getElementById('time').prepend('Данные устарели · ')</script></html>"""
    temp = folder / ".status.tmp"
    temp.write_text(page, encoding="utf-8")
    os.replace(temp, folder / "index.html")
    for pair, result in results.items():
        if result != "ok":
            print(*pair, result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--preview", type=Path, help="Activate the signed candidate's images manifest after publishing")
    options = parser.parse_args()
    main(options.folder, options.preview)
