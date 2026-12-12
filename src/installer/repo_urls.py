"""HTTPS locations for the signed FurrOS package repository."""

import re
from urllib.parse import urlsplit


def repository_urls(values):
    urls = []
    for candidate in values:
        if not isinstance(candidate, str) or not re.fullmatch(
            r"https://[A-Za-z0-9.-]+(?::[0-9]+)?(?:/[A-Za-z0-9._/-]*)?", candidate
        ):
            raise ValueError("Expected a plain HTTPS repository URL.")
        address = urlsplit(candidate)
        hostname = (address.hostname or "").rstrip(".")
        if not hostname or hostname == "invalid" or hostname.endswith(".invalid"):
            raise ValueError("The repository URL still points to a placeholder.")
        url = candidate.rstrip("/")
        if url not in urls:
            urls.append(url)
    if not urls:
        raise ValueError("No HTTPS repository URLs configured.")
    return urls


def mirrorlist_text(urls):
    return "".join(f"Server = {url}\n" for url in repository_urls(urls))


def read_mirrorlist(path, *, project_version=None):
    lines = (line.strip() for line in path.read_text(encoding="utf-8").splitlines())
    entries = [re.fullmatch(r"Server\s*=\s*(\S+)", line)
               for line in lines if line and not line.startswith("#")]
    if not all(entries):
        raise ValueError("Unexpected directive in the mirrorlist.")
    urls = repository_urls(entry[1] for entry in entries)
    if project_version is None:
        return urls
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]{0,62}", project_version):
        raise ValueError("Invalid FurrOS repository version.")
    project_paths = {f"https://{host}/repo/x86_64" for host in ("furros.xyz", "furros.online", "furros.ru")}
    return list(dict.fromkeys(
        url.removesuffix("/x86_64") + f"/{project_version}/x86_64" if url in project_paths else url
        for url in urls
    ))
