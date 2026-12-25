"""Write the seed files for one fuzz target: seeds.py <target> <tests/cases> <output folder>."""
import hashlib
import html
import re
import sys
from pathlib import Path

target, cases, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
seeds: set[bytes] = set()
for d in sorted(p for p in cases.iterdir() if p.is_dir()):
    xsl, xml = d / "style.xsl", d / "input.xml"
    if not (xsl.exists() and xml.exists()):
        continue
    s, x = xsl.read_bytes(), xml.read_bytes()
    is_html = (d / "options.json").exists() and "--html" in (d / "options.json").read_text(encoding="utf-8")
    if target == "xml" and not is_html:
        seeds.add(x)
    elif target == "html" and is_html:
        seeds.add(x)
    elif target == "xpath":
        for e in re.findall(rb'(?:select|test)="([^"]*)"', s):
            seeds.add(html.unescape(e.decode("utf-8", "replace")).encode())
    elif target == "compile":
        seeds.add(s)
    elif (target == "transform" or target.startswith("capi_")) and b"\0" not in s:  # stylesheet, NUL, document
        seeds.add(s + b"\0" + x)
if target == "capi_params":  # the function and the element that target registers, and parameters
    head = b'<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:f="urn:fuzz" extension-element-prefixes="f"><xsl:param name="p"/>'
    for body, params in ((b'<o a="{f:last(1, $p)}"><xsl:copy-of select="f:last($p, //a)"/><f:mark/></o>', b"\1p\0//a\0q\0'x'"),
                         (b"<xsl:for-each select=\"f:last(document('style.xsl')//*)\"><f:mark><xsl:fallback/></f:mark><xsl:value-of select=\"f:last()\"/></xsl:for-each>", b"\0p\0f:last(3)"),
                         (b'<xsl:variable name="v"><f:mark/><b/></xsl:variable><xsl:copy-of select="f:last($v)"/><xsl:value-of select="$p"/>', b"\0p\0document('input.xml')")):
        seeds.add(head + b'<xsl:template match="/">' + body + b"</xsl:template></xsl:stylesheet>\0<doc><a>1</a><a>2</a></doc>\0" + params)
for b in seeds:
    if 0 < len(b) <= 16384:
        (out / hashlib.sha1(b).hexdigest()).write_bytes(b)
