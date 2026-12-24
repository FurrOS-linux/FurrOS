#!/usr/bin/env python3
"""Process approved signing requests from a private spool."""

import argparse
import json
import logging
from pathlib import Path
import re
import subprocess

from release_signer import sign


LOG = logging.getLogger(__name__)
REQUEST_ID = re.compile(r"[a-f0-9]{64}\.json")


def process(spool, key_root, keys):
    approved = spool / "approved"
    rejected = spool / "rejected"
    completed = spool / "completed"
    for request in sorted(approved.iterdir()):
        if not REQUEST_ID.fullmatch(request.name) or request.is_symlink() or not request.is_file():
            continue
        job = request.stem
        output = spool / "signed" / job
        try:
            sign(request, spool / "incoming" / job, output, key_root, keys)
        except (ValueError, KeyError, TypeError, FileNotFoundError) as error:
            LOG.error("Request %s rejected: %s", job, error)
            request.rename(rejected / request.name)
        except (OSError, subprocess.SubprocessError):
            LOG.exception("Request %s could not be signed", job)
        else:
            request.rename(completed / request.name)
            LOG.info("Request %s signed", job)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("spool", "key_root", "fingerprints"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    keys = json.loads(args.fingerprints.read_text(encoding="utf-8"))
    process(args.spool, args.key_root, keys)


if __name__ == "__main__":
    main()
