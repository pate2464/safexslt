"""Run the REAL xsltproc (libxslt 1.1.45, libxml2 2.11.9) in the current directory, to look up how it behaves:

  uv run --project harness python harness/real.py [options] style.xsl input.xml

Prints its stdout, its stderr and the exit code.
"""
import ctypes
import os
import subprocess
import sys
from pathlib import Path

exe = Path(__file__).resolve().parent.parent / "third_party/capi/bin/xsltproc.exe"
if os.name == "nt":
    ctypes.windll.kernel32.SetErrorMode(0x8003)  # no error windows when it crashes
try:
    r = subprocess.run([str(exe), *sys.argv[1:]], capture_output=True, timeout=30, input=b"" if sys.stdin.isatty() else sys.stdin.buffer.read())
except subprocess.TimeoutExpired:
    sys.exit("real xsltproc: no end after 30 s")
out = sys.stdout.buffer
out.write(b"--- stdout\n" + r.stdout.replace(b"\r\n", b"\n") + b"\n--- stderr\n" + r.stderr.replace(b"\r\n", b"\n") + f"\n--- exit {r.returncode & 0xFFFFFFFF}\n".encode())
