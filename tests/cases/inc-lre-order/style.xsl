<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"><p1><xsl:value-of select="a b"/></p1></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="//b"><p2><xsl:value-of select="a b"/></p2></xsl:template>
</xsl:stylesheet>