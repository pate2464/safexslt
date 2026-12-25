"""Hours of real work on our C library: soak.py <php|python|docbook> <seconds> <repo> (harness/linux/run.sh soak, in the hosts image).

  docbook  harness/capi/soak.c: DocBook, yelp and tests/cases/soak-* built again and again, every result compared with the real library's
  python   tests/soak/python/soak.py <seconds>            lxml in a thread pool
  php      tests/soak/php/index.php behind PHP-FPM (4 workers that are never replaced) and nginx, asked by
           tests/soak/php/check.py <base url> <seconds>

The python and php programs must print a line of JSON at least every 10 seconds, {"done": <answers so far>, "wrong": <wrong
answers so far>} (more keys are kept in the log), and exit 0 when nothing was wrong. The folder of the repo is read-only.

Every 10 seconds the memory of the processes that hold our library goes into /out/<kind>.csv. The run fails on a crash, a
wrong answer, a program that stops answering for 2 minutes, or growth: at the end more memory than after the warm-up
(10 minutes, or a quarter of a shorter run) plus 5% plus 8 MB. Result: /out/<kind>.json.
"""
import json
import os
import queue
import subprocess
import sys
import threading
import time
from pathlib import Path

KIND, SECONDS, REPO = sys.argv[1], int(sys.argv[2]), Path(sys.argv[3])
OUT = Path("/out")
ENV = {**os.environ, "LD_LIBRARY_PATH": "/ours:/opt/judge/lib"}
CORPUS = [("docbook", "html/docbook.xsl", "article.xml"), ("docbook", "html/docbook.xsl", "book.xml"), ("docbook", "xhtml/docbook.xsl", "article.xml"),
          ("docbook", "fo/docbook.xsl", "article.xml"), ("docbook", "html/docbook.xsl", "refentry.xml"),
          ("yelp", "xslt/docbook/html/db2html.xsl", "book.xml"), ("yelp", "xslt/mallard/html/mal2html.xsl", "mallard.xml")]


def docbook() -> tuple[list[str], list[subprocess.Popen]]:
    lines = [f"{c}-{x.replace('/', '-')}-{d}\t{REPO}/third_party/corpus/{c}/{x}\t{REPO}/harness/corpus/docs/{d}" for c, x, d in CORPUS]
    lines += [f"{p.name}\t{p}/style.xsl\t{p}/input.xml" for p in sorted((REPO / "tests/cases").glob("soak-*"))]
    exe, want, todo = "/tmp/soak", Path("/tmp/want"), Path("/tmp/cases.txt")
    want.mkdir()
    todo.write_text("\n".join(lines) + "\n")
    subprocess.run(["gcc", "-O1", "-w", "-I/opt/judge/include", "-I/opt/judge/include/libxml2", str(REPO / "harness/capi/soak.c"), "-o", exe, "-L/opt/judge/lib",
                    "-lexslt", "-lxslt", "-lxml2"], check=True)
    real = {**ENV, "LD_LIBRARY_PATH": "/opt/judge/lib"}
    subprocess.run([exe, "record", str(want), "0", str(todo)], env=real, check=True, timeout=600)
    # Whatever the real library can't build or doesn't build twice the same is no test.
    good = [x for x in lines if (want / x.split("\t")[0]).exists()]
    todo.write_text("\n".join(good) + "\n")
    subprocess.run([exe, "run", str(want), "1", str(todo)], env=real, check=True, timeout=600, stdout=subprocess.DEVNULL)
    print(f"{len(good)} documents; the real library answers the same each time", flush=True)
    return [exe, "run", str(want), str(SECONDS), str(todo)], []


def python() -> tuple[list[str], list[subprocess.Popen]]:
    ENV["PYTHONPATH"] = "/src/lxml/src"
    return ["/venv/bin/python", "-B", str(need("tests/soak/python/soak.py")), str(SECONDS)], []


def php() -> tuple[list[str], list[subprocess.Popen]]:
    page, check = need("tests/soak/php/index.php"), need("tests/soak/php/check.py")
    Path("/tmp/fpm.conf").write_text("[global]\nerror_log = /out/php-fpm.log\ndaemonize = no\n[www]\nlisten = /tmp/fpm.sock\npm = static\npm.max_children = 4\n"
                                     "pm.max_requests = 0\nclear_env = no\ncatch_workers_output = yes\n")
    Path("/tmp/nginx.conf").write_text(
        "daemon off; pid /tmp/nginx.pid; error_log /out/nginx.log; worker_processes 1; events {} http { access_log off;\n"
        + "".join(f"{x}_temp_path /tmp/{x};\n" for x in ("client_body", "proxy", "fastcgi", "uwsgi", "scgi"))
        + f"server {{ listen 127.0.0.1:8080; location / {{ include /etc/nginx/fastcgi_params; fastcgi_param SCRIPT_FILENAME {page}; fastcgi_pass unix:/tmp/fpm.sock; }} }} }}\n")
    (OUT / "php-fpm.log").unlink(missing_ok=True)
    fpm = subprocess.Popen(["php-fpm8.3", "-y", "/tmp/fpm.conf"], env=ENV)
    while not Path("/tmp/fpm.sock").exists():
        if fpm.poll() is not None:
            sys.exit("PHP-FPM did not start:\n" + (OUT / "php-fpm.log").read_text())
        time.sleep(0.1)
    web = subprocess.Popen(["nginx", "-c", "/tmp/nginx.conf"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    return ["python3", "-B", str(check), "http://127.0.0.1:8080/", str(SECONDS)], [fpm, web]


def need(path: str) -> Path:
    if not (REPO / path).exists():
        sys.exit(f"{path} does not exist")
    return REPO / path


def memory_kb() -> int:
    """Memory of all processes that have our library loaded."""
    total = 0
    for p in Path("/proc").glob("[0-9]*"):
        try:
            if "/ours/libxslt.so.1" in (p / "maps").read_text():
                total += next(int(x.split()[1]) for x in (p / "smaps_rollup").read_text().splitlines() if x.startswith("Pss:"))
        except (OSError, StopIteration):
            pass  # it ended meanwhile
    return total


def main() -> int:
    cmd, helpers = {"docbook": docbook, "python": python, "php": php}[KIND]()
    p = subprocess.Popen(cmd, env=ENV if KIND != "php" else None, stdout=subprocess.PIPE, stderr=(OUT / f"{KIND}.stderr.txt").open("w"), text=True, cwd="/tmp")
    lines: queue.Queue[str] = queue.Queue()
    threading.Thread(target=lambda: [lines.put(x) for x in p.stdout], daemon=True).start()
    start = heard = time.monotonic()
    samples, last, problems = [], {"done": 0, "wrong": 0}, []
    with (OUT / f"{KIND}.csv").open("w") as csv, (OUT / f"{KIND}.log").open("w") as log:
        csv.write("seconds,memory_kb,done,wrong\n")
        while True:
            ended = p.poll() is not None
            while not lines.empty():
                x = lines.get()
                log.write(x)
                try:
                    last = {**last, **json.loads(x)}
                    heard = time.monotonic()
                except ValueError:
                    pass
            t = time.monotonic() - start
            if ended:
                break
            if (kb := memory_kb()):
                samples.append((t, kb))
                csv.write(f"{t:.0f},{kb},{last['done']},{last['wrong']}\n")
                csv.flush()
            if any(h.poll() is not None for h in helpers) or time.monotonic() - heard > 120 or t > SECONDS + 300:
                problems.append("a server process ended" if any(h.poll() is not None for h in helpers) else "the program stopped answering")
                p.kill()
                break
            time.sleep(min(10, max(1, SECONDS / 60)))
    for h in helpers:
        h.terminate()
    if p.wait() < 0 and not problems:
        problems.append(f"CRASH: signal {-p.returncode}")
    elif p.returncode and not last["wrong"] and not problems:
        problems.append(f"the program ended with exit code {p.returncode}")
    fpm_log = OUT / "php-fpm.log"
    if KIND == "php" and (n := fpm_log.read_text().count("exited on signal")):
        problems.append(f"CRASH: {n} PHP workers ended by a signal (php-fpm.log)")
    if last["wrong"]:
        problems.append(f"{last['wrong']} wrong answers")
    if not last["done"]:
        problems.append("no answer at all")
    if not samples:
        problems.append("our library was never loaded")
    else:
        warm = next((kb for t, kb in samples if t >= min(600, SECONDS / 4)), samples[-1][1])
        end = max(kb for _, kb in samples[-3:])
        if end > warm * 1.05 + 8192:
            problems.append(f"memory grew from {warm} KB after the warm-up to {end} KB")
        last.update(memory_warm_kb=warm, memory_end_kb=end, memory_max_kb=max(kb for _, kb in samples))
    res = {"kind": KIND, "seconds": round(time.monotonic() - start), "problems": problems, **last}
    (OUT / f"{KIND}.json").write_text(json.dumps(res, indent=1))
    print(json.dumps(res, indent=1))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
