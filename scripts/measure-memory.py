#!/usr/bin/env python3
"""Idle memory (NFR-03) on macOS.

Adds up the memory footprint (what Activity Monitor shows as "Memory") of the
running Grimoire process and the WebKit processes that draw its window.
WebKit's helpers are started by launchd rather than by the app, so they are
matched by start time: within 15 seconds after Grimoire started.

Open the app, use it as described in docs/performance.md, leave it idle for
about 30 seconds, then run: python3 -I scripts/measure-memory.py
"""

import re
import subprocess
import sys
from datetime import datetime

BUDGET_MB = 300


def run(*args: str) -> str:
    return subprocess.run(args, capture_output=True, text=True, check=False).stdout


def started(pid: int) -> datetime:
    return datetime.strptime(run("ps", "-o", "lstart=", "-p", str(pid)).strip(), "%a %b %d %H:%M:%S %Y")


def footprint(pid: int) -> int:
    out = run("footprint", "--noCategories", "-f", "bytes", str(pid))
    m = re.search(r"Footprint: (\d+) B", out)
    return int(m.group(1)) if m else 0


def main() -> int:
    pids = [int(p) for p in run("pgrep", "-x", "grimoire").split()]
    if not pids:
        print("Grimoire is not running", file=sys.stderr)
        return 1
    app = pids[0]
    app_start = started(app)
    group = [app]
    for p in (int(x) for x in run("pgrep", "-f", "com.apple.WebKit").split()):
        delta = (started(p) - app_start).total_seconds()
        if 0 <= delta <= 15:
            group.append(p)

    total = 0
    for p in group:
        name = run("ps", "-o", "comm=", "-p", str(p)).strip().rsplit("/", 1)[-1]
        size = footprint(p)
        total += size
        print(f"{name:<40} pid {p:<7} {size / 2**20:7.0f} MB")
    print(f"total: {total / 2**20:.0f} MB (budget {BUDGET_MB} MB)")
    return 0 if total / 2**20 < BUDGET_MB else 2


if __name__ == "__main__":
    sys.exit(main())
