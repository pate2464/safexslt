<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="v" select="/r/a |"/>
  <xsl:template match="/">
    <out><val><xsl:value-of select="$v"/></val><cnt><xsl:value-of select="count($v)"/></cnt><self><xsl:if test="/r |">yes</xsl:if></self><fe><xsl:for-each select="/r/a |"><xsl:value-of select="."/></xsl:for-each></fe><u><xsl:for-each select="/r/b|/r/a|"><xsl:value-of select="name()"/></xsl:for-each></u><co><xsl:copy-of select="/r/b |"/></co></out>
  </xsl:template>
</xsl:stylesheet>