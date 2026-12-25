<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <xsl:call-template name="t">
    <xsl:with-param name="p" select="1+"><a/></xsl:with-param>
  </xsl:call-template>
</xsl:template>
<xsl:template name="t">
  <out/>
</xsl:template>
</xsl:stylesheet>