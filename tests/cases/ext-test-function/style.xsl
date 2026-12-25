<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/">
  <xsl:template match="/">
    <a><xsl:value-of select="libxslt:test('SUCCESS')"/></a>
    <b><xsl:value-of select="string-length(libxslt:test('XY'))"/></b>
    <c><xsl:if test="libxslt:test('YES')">yes</xsl:if></c>
  </xsl:template>
</xsl:stylesheet>