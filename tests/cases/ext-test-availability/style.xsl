<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/">
  <xsl:template match="/">
    <a><xsl:value-of select="function-available('libxslt:test')"/></a>
    <b><xsl:value-of select="element-available('libxslt:test')"/></b>
    <c><xsl:value-of select="function-available('libxslt:node-set')"/></c>
    <d><xsl:value-of select="element-available('libxslt:debug')"/></d>
  </xsl:template>
</xsl:stylesheet>