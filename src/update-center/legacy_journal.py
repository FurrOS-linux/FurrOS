#!/usr/bin/env python3
"""Finish a transaction started by the 4.7 CLI before pacman replaced its helpers."""

import os
import sys

JOURNAL = "/usr/lib/furros/update-center/update_journal"
os.execv(JOURNAL, [JOURNAL, *sys.argv[1:]])
