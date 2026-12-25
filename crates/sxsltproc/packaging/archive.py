"""Make the archive with the program out of a wheel: a zip for Windows, a .tar.gz for the others.

  python crates/sxsltproc/packaging/archive.py <wheel> <output folder>

The wheel is built first (see pyproject.toml), so both hold the same program. Nothing is published.
"""

from __future__ import annotations

import io
import sys
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PLATFORMS = {
    ("win", "amd64"): "windows-x64",
    ("win", "arm64"): "windows-arm64",
    ("manylinux", "x86_64"): "linux-x86_64",
    ("manylinux", "aarch64"): "linux-aarch64",
    ("macosx", "x86_64"): "macos-x86_64",
    ("macosx", "arm64"): "macos-arm64",
}


def platform(tag: str) -> str:
    for (system, machine), name in PLATFORMS.items():
        if tag.startswith(system) and tag.endswith(machine):
            return name
    sys.exit(f"unknown platform {tag}")


def main() -> int:
    wheel, out = Path(sys.argv[1]), Path(sys.argv[2])
    # safexslt-<version>-py3-none-<platform>.whl
    version, tag = wheel.stem.split("-")[1], wheel.stem.split("-")[-1]
    with zipfile.ZipFile(wheel) as z:
        entry = next(n for n in z.namelist() if "/scripts/sxsltproc" in n)
        files = {Path(entry).name: (z.read(entry), 0o755)}
    for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE"):
        files[name] = ((ROOT / name).read_bytes(), 0o644)
    files["README.md"] = ((ROOT / "crates/sxsltproc/README.md").read_bytes(), 0o644)

    out.mkdir(parents=True, exist_ok=True)
    folder = f"sxsltproc-{version}-{platform(tag)}"
    # Fixed dates and owners: the same files always give the same archive.
    if tag.startswith("win"):
        archive = out / f"{folder}.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
            for name, (data, mode) in files.items():
                info = zipfile.ZipInfo(f"{folder}/{name}", (1980, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = mode << 16
                z.writestr(info, data)
    else:
        archive = out / f"{folder}.tar.gz"
        with tarfile.open(archive, "w:gz") as t:
            for name, (data, mode) in files.items():
                info = tarfile.TarInfo(f"{folder}/{name}")
                info.size, info.mode = len(data), mode
                t.addfile(info, io.BytesIO(data))
    print(archive)
    return 0


if __name__ == "__main__":
    sys.exit(main())
