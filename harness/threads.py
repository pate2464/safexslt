"""How many CPU threads the gate and the difftests may use: all of them.

  python harness/threads.py      # prints the number (harness/linux/run.sh asks this way, from inside WSL)
"""

from __future__ import annotations

import os


def threads() -> int:
    return os.cpu_count() or 1


if __name__ == "__main__":
    print(threads())
