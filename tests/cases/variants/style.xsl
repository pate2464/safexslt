<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- xpath1() is an alias for xpointer() (xpointer-2.11.9.c:1005-1006). -->
<a><xsl:copy-of select="document('target.xml#xpath1(//p)')"/></a>
<!-- An expression that selects nothing: an EMPTY node-set. -->
<b><xsl:value-of select="count(document('target.xml#xpointer(//nope)'))"/></b>
<!-- A non-node-set value is "improper": the fragment is empty. -->
<c><xsl:value-of select="count(document('target.xml#xpointer(count(//p))'))"/></c>
<!-- "Short evaluation" (:1263-1266): trailing text after a part is ignored. -->
<d><xsl:copy-of select="document('target.xml#xpointer(//p[1])junk')"/></d>
<!-- An unterminated part is XPTR_SYNTAX_ERROR (:999-1003): empty. -->
<e><xsl:value-of select="count(document('target.xml#xpointer(//p[1]'))"/></e>
<!-- xpointer(/) evaluates "/" with the context node = the DOCUMENT node. -->
<f><xsl:copy-of select="document('target.xml#xpointer(/test/doc)')"/></f>
</out>
</xsl:template>
</xsl:stylesheet>