"""Asks index.php again and again and checks each answer: check.py <base url> <seconds>.

Prints a line of JSON every 5 seconds, {"done": answers, "wrong": wrong answers}; the first wrong ones go to stderr.
Exit code 0: none was wrong.
"""
import json
import random
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import urlencode

EXPECTED = {p.stem: p.read_bytes() for p in sorted((Path(__file__).resolve().parents[1] / "expected").glob("soak-*.txt"))}
BASE, SECONDS = sys.argv[1], int(sys.argv[2])
lock = threading.Lock()
counts = {"done": 0, "wrong": 0}


def question(rng: random.Random) -> tuple[dict, bytes]:
    n, case, do = rng.randrange(1000), rng.choice(list(EXPECTED)), rng.choice(["new", "new", "cached", "callback", "broken-style", "broken-input"])
    want = {
        "callback": f"<o>LOUD!{n}stressed</o>\n".encode(),
        "broken-style": b"error: ",
        "broken-input": b"error: Opening and ending tag mismatch: y line 1 and x",
    }.get(do, EXPECTED[case])
    return {"do": do, "case": case, "n": n}, want


def work(seed: int, end: float) -> None:
    rng = random.Random(seed)
    while time.monotonic() < end:
        ask, want = question(rng)
        try:
            with urllib.request.urlopen(f"{BASE}?{urlencode(ask)}", timeout=60) as answer:
                got = answer.read()
        except (OSError, urllib.error.URLError) as e:
            got = f"no answer: {e}".encode()
        good = got.startswith(want) if want.startswith(b"error: ") else got == want
        with lock:
            counts["done"] += 1
            if not good:
                counts["wrong"] += 1
                if counts["wrong"] <= 20:
                    print(f"{ask}: got {got[:600]!r}\n  instead of {want[:600]!r}", file=sys.stderr, flush=True)


end = time.monotonic() + SECONDS
threads = [threading.Thread(target=work, args=(seed, end), daemon=True) for seed in range(8)]
for t in threads:
    t.start()
while any(t.is_alive() for t in threads):
    time.sleep(min(5, max(0.2, end - time.monotonic())))
    with lock:
        print(json.dumps(counts), flush=True)
sys.exit(1 if counts["wrong"] else 0)
