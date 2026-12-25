"""``python -m safexslt style.xsl input.xml`` runs ``sxsltproc``."""

import subprocess
import sys

from safexslt import program

sys.exit(subprocess.run([program(), *sys.argv[1:]]).returncode)
