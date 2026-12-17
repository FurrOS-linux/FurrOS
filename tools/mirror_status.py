"""Publish small HTTPS range checks. Run with a five-minute systemd timer."""
import concurrent.futures
import datetime
import html
import http.client
import os
from pathlib import Path
import sys
import urllib.request

HOSTS = ("furros.xyz", "furros.ru", "furros.online")
IMAGES = {
    "4.3.2.1 · Arch Lite": ("4.3.2.1-r4", "furros-1.0-beta.4.3.2.1-r4b", 2445475840),
    "4.3.2.1 · Arch Offline": ("4.3.2.1-r4", "furros-offline-1.0-beta.4.3.2.1-r4b", 4865916928),
    "4.5 · Ubuntu": ("4.5", "furros-ubuntu-1.0-beta.4.5", 2840985600),
    "4.5 · Arch Lite": ("4.5", "furros-1.0-beta.4.5", 2112913408),
    "4.5 · Arch Offline": ("4.5", "furros-offline-1.0-beta.4.5", 4830961664),
}


def probe(pair):
    host, label = pair
    version, name, size = IMAGES[label]
    url = f"https://{host}/downloads/releases/v1.0-beta.{version}/{name}-x86_64.iso"
    request = urllib.request.Request(url, headers={"User-Agent": "furros-downloader/1.0", "Range": "bytes=1-32", "Accept-Encoding": "identity"})
    try:
        with urllib.request.urlopen(request, timeout=8) as response:
            if response.geturl() != url or len(response.read(32)) != 32:
                return "bad"
            if response.status == 206 and response.headers.get("Content-Range") == f"bytes 1-32/{size}":
                return "ok"
            if response.status == 200 and response.headers.get("Content-Length") == str(size):
                return "full"
    except (OSError, ValueError, http.client.HTTPException):
        pass
    return "bad"


def main(folder):
    pairs = [(host, label) for label in IMAGES for host in HOSTS]
    with concurrent.futures.ThreadPoolExecutor(5) as pool:
        results = dict(zip(pairs, pool.map(probe, pairs)))
    when = datetime.datetime.now(datetime.timezone.utc)
    state = {"ok": "Доступно", "full": "Только целиком", "bad": "Ошибка"}
    rows = ""
    for label in IMAGES:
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
td,th{padding:16px;border-bottom:1px solid #55384a;white-space:nowrap}p{color:#d7c3d0}.ok{color:#84f2df}.bad{color:#ff92aa}.full{color:#ffdb93}</style>
<h1>Зеркала FurrOS</h1>""" + f"""
<p id="time">Последняя проверка {when:%d.%m.%Y %H:%M} UTC · интервал 5 минут</p>
<section><table><thead><tr><th>Образ</th>{header}</tr></thead><tbody>{rows}</tbody></table></section>
<p>Проверяем с сервера FurrOS, отдаёт ли зеркало запрошенные 32 байта и верный размер ISO.
«Только целиком» означает, что зеркало проигнорировало запрос части файла. Полный образ при этой проверке не скачивается.</p>
<script>if(Date.now() - {int(when.timestamp()*1000)} > 720000) document.getElementById('time').prepend('Данные устарели · ')</script></html>"""
    temp = folder / ".status.tmp"
    temp.write_text(page, encoding="utf-8")
    os.replace(temp, folder / "index.html")
    for pair, result in results.items():
        if result != "ok":
            print(*pair, result)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
