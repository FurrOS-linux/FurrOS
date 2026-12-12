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


def read_mirrorlist(path):
    lines = (line.strip() for line in path.read_text(encoding="utf-8").splitlines())
    entries = [re.fullmatch(r"Server\s*=\s*(\S+)", line)
               for line in lines if line and not line.startswith("#")]
    if not all(entries):
        raise ValueError("Unexpected directive in the mirrorlist.")
    return repository_urls(entry[1] for entry in entries)
