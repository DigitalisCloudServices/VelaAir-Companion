# SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Fail when a source file is over its line budget, so each file keeps to one job."""

from pathlib import Path
import sys

LIMIT = 300


def main(names: list[str]) -> int:
    """Check the given files and return the process exit code."""
    over = 0
    for name in names:
        count = len(Path(name).read_text(encoding="utf-8").splitlines())
        if count > LIMIT:
            print(f"{name}: {count} lines, limit {LIMIT}. Split it by job.", file=sys.stderr)
            over += 1
    return 1 if over else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
