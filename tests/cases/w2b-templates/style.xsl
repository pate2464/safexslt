<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:apply-templates select="item"/><xsl:apply-templates select="item" mode="up"/></out>
  </xsl:template>
  <xsl:template match="item">[<xsl:value-of select="."/>]</xsl:template>
  <xsl:template match="item" mode="up">(<xsl:value-of select="."/>)</xsl:template>
</xsl:stylesheet>