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
