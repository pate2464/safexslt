"""Compare the symbol tables of our C libraries with the real ones: symbols.py <our folder> <real folder>.

Prints per library: SONAME, needed libraries, and every exported name (with its version) that only one side has. The full
tables go to reports/run/symbols/. Exits 1 when something the real library exports is missing or has another version.
Extra names of ours are listed and are no error: the judge was built without some of libxslt's optional parts.
"""
import re
import subprocess
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent.parent / "reports" / "run" / "symbols"


def exported(lib: Path) -> set[str]:
    """`name@@VERSION` for each defined dynamic symbol; the version nodes themselves (type A) are left out."""
    r = subprocess.run(["nm", "-D", "--defined-only", "--with-symbol-versions", str(lib)], capture_output=True, text=True, check=True)
    return {f[-1] for line in r.stdout.splitlines() if (f := line.split())[-2] != "A"}


def dynamic(lib: Path) -> list[str]:
    r = subprocess.run(["readelf", "-dW", str(lib)], capture_output=True, text=True, check=True)
    return [f"{k} {v}" for k, v in re.findall(r"\((SONAME|NEEDED)\).*\[(.*)\]", r.stdout)]


def main() -> int:
    ours, real = Path(sys.argv[1]), Path(sys.argv[2])
    OUT.mkdir(parents=True, exist_ok=True)
    bad = 0
    for name in ("libxslt.so.1", "libexslt.so.0"):
        o, r = exported(ours / name), exported(real / name)
        for side, lib, names in (("ours", ours / name, o), ("real", real / name, r)):
            (OUT / f"{name}-{side}.txt").write_text("\n".join([*dynamic(lib), "", *sorted(names)]) + "\n")
        print(f"{name}: {len(r & o)}/{len(r)} of the real exports, same name and version")
        print(f"  ours: {', '.join(dynamic(ours / name))}\n  real: {', '.join(dynamic(real / name))}")
        for label, names in (("missing", r - o), ("only in ours", o - r)):
            if names:
                print(f"  {label}: {', '.join(sorted(names))}")
        bad += len(r - o)
        if [d for d in dynamic(ours / name) if d.startswith("SONAME")] != [f"SONAME {name}"]:
            print("  wrong SONAME"); bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
