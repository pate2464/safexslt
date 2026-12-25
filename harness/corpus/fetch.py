"""Download the real-world stylesheet corpora into third_party/corpus (not committed). Safe to re-run.

  uv run --project harness python harness/corpus/fetch.py
"""
import hashlib
import io
import shutil
import sys
import tarfile
import urllib.request
from pathlib import Path

DEST = Path(__file__).resolve().parent.parent.parent / "third_party" / "corpus"
CORPORA = {  # name: (url, sha256, the folder inside the archive)
    "docbook": ("https://github.com/docbook/xslt10-stylesheets/releases/download/release%2F1.79.2/docbook-xsl-1.79.2.tar.bz2",
                "316524ea444e53208a2fb90eeb676af755da96e1417835ba5f5eb719c81fa371", "docbook-xsl-1.79.2"),
    # The edition for documents without a namespace. gtk-doc needs it: with the other one its own templates match nothing.
    "docbook-nons": ("https://github.com/docbook/xslt10-stylesheets/releases/download/release%2F1.79.2/docbook-xsl-nons-1.79.2.tar.bz2",
                     "ee8b9eca0b7a8f89075832a2da7534bce8c5478fc8fc2676f512d5d87d832102", "docbook-xsl-nons-1.79.2"),
    "yelp": ("https://download.gnome.org/sources/yelp-xsl/42/yelp-xsl-42.4.tar.xz",
             "fdebb07eb2e66a7fb7a0dce6ad8248ad29a4bbb134ba829128ca104f58abd7d1", "yelp-xsl-42.4"),
    "gtk-doc": ("https://download.gnome.org/sources/gtk-doc/1.37/gtk-doc-1.37.1.tar.xz",
                "2dfab35ba4568b979590af2a7694714ed964bffff0ae0e22a1b64e8d73ddbae0", "gtk-doc-1.37.1"),
    # The stylesheets behind most man pages written in AsciiDoc (git's among them), and DocBook files its own tests keep.
    "asciidoc": ("https://github.com/asciidoc-py/asciidoc-py/releases/download/10.2.1/asciidoc-10.2.1.tar.gz",
                 "aa7be8ae894f6cc1e67784d76ffa6c6b9e9f96efdc695db43c6bd63820e5072b", "asciidoc-10.2.1"),
}
# These import DocBook by this address. Their users have an XML catalog that points to a local copy; here the files name it.
CURRENT = "http://docbook.sourceforge.net/release/xsl/current/"
REWRITE = {"gtk-doc": (CURRENT, "../docbook-nons/"), "asciidoc": (CURRENT, "../../../../docbook-nons/")}


def main() -> int:
    DEST.mkdir(parents=True, exist_ok=True)
    for name, (url, sha, top) in CORPORA.items():
        mark = DEST / f"{name}.sha256"
        old, new = REWRITE.get(name, ("", ""))
        done = f"{sha} {old} -> {new}" if old else sha
        if mark.exists() and mark.read_text() == done:
            continue
        data = urllib.request.urlopen(url, timeout=120).read()
        if (got := hashlib.sha256(data).hexdigest()) != sha:
            sys.exit(f"{name}: sha256 is {got}, expected {sha}")
        tmp = DEST / f"{name}.tmp"
        shutil.rmtree(tmp, ignore_errors=True)
        with tarfile.open(fileobj=io.BytesIO(data)) as t:
            t.extractall(tmp, filter="data")
        if (DEST / name).exists():
            shutil.rmtree(DEST / name)
        (tmp / top).rename(DEST / name)
        shutil.rmtree(tmp)
        for f in (DEST / name).rglob("*.xsl") if old else []:
            f.write_bytes(f.read_bytes().replace(old.encode(), new.encode()))
        mark.write_text(done)
        print(f"{name}: ready")
    return 0


if __name__ == "__main__":
    sys.exit(main())
