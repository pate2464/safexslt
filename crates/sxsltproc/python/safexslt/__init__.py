"""The program ``sxsltproc``, a memory-safe replacement for ``xsltproc``."""

from __future__ import annotations

import os
import shutil
import sys
import sysconfig

__all__ = ["program"]


def program() -> str:
    """The path of the installed ``sxsltproc``, for ``subprocess.run([safexslt.program(), "style.xsl", "input.xml"])``."""
    name = "sxsltproc.exe" if os.name == "nt" else "sxsltproc"
    user = sysconfig.get_path("scripts", f"{os.name}_user")
    for folder in (sysconfig.get_path("scripts"), user, os.path.dirname(sys.executable)):
        path = os.path.join(folder, name)
        if os.path.isfile(path):
            return path
    found = shutil.which(name)
    if found is None:
        raise FileNotFoundError(f"{name} is not installed next to this package")
    return found
