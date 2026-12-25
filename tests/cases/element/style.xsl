<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- element(/1/1/1) is a ChildSeq from the DOCUMENT node (:1030-1032). -->
<a><xsl:copy-of select="document('target.xml#element(/1/1/1)')"/></a>
<!-- element(name) parses a NAME and runs a ChildSeq from its ID lookup
     (:1035-1046) — element(d1) finds <doc id="d1">, element(d1/1) walks on. -->
<b><xsl:copy-of select="document('target.xml#element(d1)')"/></b>
<c><xsl:copy-of select="document('target.xml#element(d1/1)')"/></c>
<!-- A body that is not a NameStartChar is XP_ERROR(XPATH_EXPR_ERROR), a HARD
     stop for the cascade (:1036-1041) — the next part is never tried. -->
<d><xsl:value-of select="count(document('target.xml#element()xpointer(//title)'))"/></d>
<e><xsl:value-of select="count(document('target.xml#element(1)xpointer(//title)'))"/></e>
<!-- An empty node-set from element() lets the cascade CONTINUE (:1146-1151). -->
<f><xsl:copy-of select="document('target.xml#element(/1/9)xpointer(//title)')"/></f>
</out>
</xsl:template>
</xsl:stylesheet>