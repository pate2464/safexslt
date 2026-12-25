<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- anomaly (XPATH_STREAMING, xpath-2.11.9.c:14402-14432): `//nope` stream-compiles to an EMPTY node-set, so
     comp->stream stays set and the later `//p[1]` (carrying '[' so NOT stream-compiled) re-runs `//nope`
     instead of evaluating itself -> count 0 (probe10 A1). -->
<a><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(//p[1])'))"/></a>
<!-- A later STREAMABLE part replaces the stream comp and selects normally:
     `//nope` + `/test` -> count 1 (probe10 C2). -->
<b><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(/test))')"/></b>
<!-- `count(//p)` carries '(' so NOT stream-compiled -> the stream flag is never
     set -> the later `//p[1]` evaluates normally -> count 1 (probe10 B2). -->
<c><xsl:value-of select="count(document('target.xml#xpointer(count(//p))xpointer(//p[1])'))"/></c>
<!-- The anomaly needs an EMPTY STREAMABLE part first: `//p[9]` carries '[' so
     NOT stream-compiled -> the later `//p[1]` wins -> count 1. -->
<d><xsl:value-of select="count(document('target.xml#xpointer(//p[9])xpointer(//p[1])'))"/></d>
<!-- Three parts: `//nope` streams empty, `//p[1]` re-runs it (empty), then
     `/test` streams fresh and wins -> count 1 (probe10 B8). -->
<e><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(//p[1])xpointer(/test))')"/></e>
<!-- A single streamable part is unaffected: `//p` alone -> count 2. -->
<f><xsl:value-of select="count(document('target.xml#xpointer(//p))')"/></f>
</out>
</xsl:template>
</xsl:stylesheet>