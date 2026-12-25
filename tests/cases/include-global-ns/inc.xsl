<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:test">
  <xsl:variable name="var" select="/n:x"/>
  <xsl:template match="/">
    <root><xsl:value-of select="$var"/></root>
  </xsl:template>
</xsl:stylesheet>