<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xml:base="sub/" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <r1><xsl:copy-of select="document('data.xml')"/></r1>
    <r2 xml:base="deep/"><xsl:copy-of select="document('data.xml')"/></r2>
  </xsl:template>
</xsl:stylesheet>