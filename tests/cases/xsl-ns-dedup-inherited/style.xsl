<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:foo="urn:b">
  <xsl:template match="/">
    <out xmlns:foo="urn:a"><xsl:apply-templates select="doc"/></out>
  </xsl:template>
  <xsl:template match="doc">
    <inner/>
  </xsl:template>
</xsl:stylesheet>