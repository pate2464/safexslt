<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- The xmlns() scheme (xpointer-2.11.9.c:1048-1079) registers a prefix for
     the LATER parts of the cascade: //t:p and /t:test match only once t is
     bound (probe8 E1/E2). -->
<a><xsl:copy-of select="document('target.xml#xmlns(t=urn:t)xpointer(//t:p)')"/></a>
<b><xsl:copy-of select="document('target.xml#xmlns(t=urn:t)xpointer(/t:test)')"/></b>
<!-- A re-registration OVERWRITES (xmlHashUpdateEntry): the LAST binding wins,
     so the urn:a registration is dead and //t:p still matches (probe8 E10).
     First-wins would select nothing. -->
<c><xsl:copy-of select="document('target.xml#xmlns(t=urn:a)xmlns(t=urn:t)xpointer(//t:p)')"/></c>
<!-- A malformed body is XPTR_SYNTAX_ERROR — neither OK nor UNKNOWN_SCHEME —
     so the cascade STOPS and the next part is NEVER tried (:1056-1077,
     :1126-1128; probe8 E6/E8). Had the part merely continued, the following
     xpointer(//plain) would select. -->
<d><xsl:value-of select="count(document('target.xml#xmlns(t)xpointer(//plain)'))"/></d>
<e><xsl:value-of select="count(document('target.xml#xmlns()xpointer(//plain)'))"/></e>
<f><xsl:value-of select="count(document('target.xml#xmlns(=urn:t)xpointer(//plain)'))"/></f>
<!-- xmlns alone pushes NOTHING on the value stack: an EMPTY node-set
     (probe8 E3) — and as a cascade tail, a part without '(' is
     XPATH_EXPR_ERROR (:963-966; probe8 E11). -->
<g><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)'))"/></g>
<h><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)plain'))"/></h>
</out>
</xsl:template>
</xsl:stylesheet>