"""Make the Windows package: a zip with libxslt.dll and libexslt.dll, which replace the files of the same name.

  python crates/safexslt-capi/packaging/windows/build.py [--include <folder>] [--out target/package] [--fixed]

--include  other headers than those in crates/safexslt-capi/include
--fixed    correct the mistakes of libxslt unless the variable SAFEXSLT_MODE says "exact"

Needs cargo and the Visual Studio Build Tools (for lib.exe). It writes one zip and publishes nothing. test.py tries the zip.
"""

from __future__ import annotations

import argparse
import os
import shutil
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
# What cargo calls the library -> what a program looks for.
LIBRARIES = {"xslt": "libxslt", "exslt": "libexslt"}
EXECUTABLE = 0x20000000  # IMAGE_SCN_MEM_EXECUTE
# One paragraph of the README. The same text stands in linux/version.sh.
ABOUT_MODE = {
    False: "Every answer is libxslt 1.1.45's, its mistakes included. The environment\nvariable SAFEXSLT_MODE=fixed gives the answer of the specification instead.",
    True: "Where libxslt 1.1.45 makes a mistake, this package gives the answer of the\nspecification. The environment variable SAFEXSLT_MODE=exact gives libxslt's.",
}


def exports(dll: Path) -> dict[str, bool]:
    """The exported names of a 64-bit DLL, and whether each is a variable (it lies outside the code)."""
    b = dll.read_bytes()
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    count, optional = struct.unpack_from("<H", b, pe + 6)[0], struct.unpack_from("<H", b, pe + 20)[0]
    sections = [struct.unpack_from("<IIII12xI", b, pe + 24 + optional + 40 * i + 8) for i in range(count)]

    def section(rva: int) -> tuple[int, ...]:
        return next(s for s in sections if s[1] <= rva < s[1] + max(s[0], s[2]))

    def at(rva: int) -> int:
        _, start, _, raw, _ = section(rva)
        return rva - start + raw

    table = at(struct.unpack_from("<I", b, pe + 24 + 112)[0])
    n, functions, names, ordinals = struct.unpack_from("<IIII", b, table + 24)
    out = {}
    for i in range(n):
        text = at(struct.unpack_from("<I", b, at(names) + 4 * i)[0])
        ordinal = struct.unpack_from("<H", b, at(ordinals) + 2 * i)[0]
        rva = struct.unpack_from("<I", b, at(functions) + 4 * ordinal)[0]
        out[b[text : b.index(b"\0", text)].decode()] = not section(rva)[4] & EXECUTABLE
    return out


def lib_exe() -> str:
    if found := shutil.which("lib"):
        return found
    installer = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "Microsoft Visual Studio/Installer/vswhere.exe"
    if installer.exists():
        r = subprocess.run([str(installer), "-latest", "-products", "*", "-find", r"VC\Tools\MSVC\**\bin\Hostx64\x64\lib.exe"], capture_output=True, text=True)
        if lines := r.stdout.split("\n")[0].strip():
            return lines
    sys.exit("lib.exe not found: install the Visual Studio Build Tools")


def import_library(dll: Path, name: str, folder: Path) -> None:
    """cargo's import library names xslt.dll. A program linked with it would not find libxslt.dll."""
    definition = folder / f"{name}.def"
    lines = [f"    {n} DATA" if data else f"    {n}" for n, data in sorted(exports(dll).items())]
    definition.write_text(f"LIBRARY {name}.dll\nEXPORTS\n" + "\n".join(lines) + "\n")
    subprocess.run([lib_exe(), "/nologo", f"/def:{definition}", f"/out:{folder / name}.lib", "/machine:x64"], check=True, stdout=subprocess.DEVNULL)
    definition.unlink()
    (folder / f"{name}.exp").unlink()


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--include", type=Path, default=ROOT / "crates/safexslt-capi/include")
    p.add_argument("--out", type=Path, default=ROOT / "target/package")
    p.add_argument("--fixed", action="store_true")
    args = p.parse_args()

    metadata = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = metadata.split("[workspace.package]")[1].split('version = "')[1].split('"')[0]
    features = ["--features", "safexslt-capi/fixed,safexslt-exslt-capi/fixed"] if args.fixed else []
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "safexslt-capi", "-p", "safexslt-exslt-capi", *features], cwd=ROOT, check=True)

    name = f"safexslt{'-fixed' * args.fixed}-{version}-windows-x64"
    folder = args.out / name
    if folder.exists():
        shutil.rmtree(folder)
    for sub in ("bin", "lib", "include", "licenses"):
        (folder / sub).mkdir(parents=True)
    for built, wanted in LIBRARIES.items():
        dll = ROOT / f"target/release/{built}.dll"
        shutil.copyfile(dll, folder / f"bin/{wanted}.dll")
        import_library(dll, wanted, folder / "lib")
        headers = sorted((args.include / wanted).glob("*.h"))
        if not {f"{built}config.h", f"{built}.h"} <= {h.name for h in headers}:
            sys.exit(f"{args.include / wanted} does not hold the installed headers")
        (folder / "include" / wanted).mkdir()
        for h in headers:
            shutil.copyfile(h, folder / "include" / wanted / h.name)
    shutil.copyfile(HERE.parent / "libxslt-Copyright.txt", folder / "licenses/libxslt-Copyright.txt")
    for text in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE"):
        shutil.copyfile(ROOT / text, folder / f"licenses/{text}.txt")
    (folder / "README.txt").write_text((HERE / "README.txt").read_text(encoding="utf-8").replace("@VERSION@", version).replace("@MODE@", ABOUT_MODE[args.fixed]), encoding="utf-8", newline="\r\n")

    archive = args.out / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for file in sorted(f for f in folder.rglob("*") if f.is_file()):
            # A fixed date: the same files always give the same zip.
            entry = zipfile.ZipInfo(file.relative_to(args.out).as_posix(), (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = 0o644 << 16
            z.writestr(entry, file.read_bytes())
    print(archive)
    return 0


if __name__ == "__main__":
    sys.exit(main())
