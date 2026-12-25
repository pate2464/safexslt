<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- An unknown scheme is XML_XPTR_UNKNOWN_SCHEME, which the cascade is allowed
     to continue past (xpointer-2.11.9.c:1126-1128). -->
<a><xsl:copy-of select="document('target.xml#bogus(1)xpointer(//p[1])')"/></a>
<!-- The FIRST part whose value is a non-empty node-set wins (:1146-1151). -->
<b><xsl:copy-of select="document('target.xml#xpointer(//title)xpointer(//p)')"/></b>
</out>
</xsl:template>
</xsl:stylesheet>