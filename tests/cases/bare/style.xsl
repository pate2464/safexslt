<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- A BARE NAME is an id() lookup (xpointer-2.11.9.c:1198-1203). -->
<a><xsl:copy-of select="document('target.xml#p1')"/></a>
<!-- An unregistered id selects nothing (:1267-1270). -->
<b><xsl:value-of select="count(document('target.xml#nothere'))"/></b>
<!-- A bare name followed by a child sequence walks down (#d1/2 -> <title>). -->
<c><xsl:copy-of select="document('target.xml#d1/2')"/></c>
<!-- xmlXPtrGetChildNo (:901): index 0 and past-the-end are EMPTY. -->
<d><xsl:value-of select="count(document('target.xml#d1/0'))"/></d>
<e><xsl:value-of select="count(document('target.xml#d1/9'))"/></e>
<!-- A node with only a TEXT child has no counted child (:905-907). -->
<f><xsl:value-of select="count(document('target.xml#p1/1'))"/></f>
<!-- Trailing text after a bare name is XPATH_EXPR_ERROR (:1271-1274). -->
<g><xsl:value-of select="count(document('target.xml#d1/1x'))"/></g>
</out>
</xsl:template>
</xsl:stylesheet>