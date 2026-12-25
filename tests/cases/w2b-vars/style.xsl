<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="top" select="count(//item)"/>
  <xsl:template match="/">
    <res><xsl:variable name="dbl" select="$top * 2"/><xsl:variable name="frag">F<xsl:value-of select="$dbl"/></xsl:variable><xsl:value-of select="$frag"/>|<xsl:value-of select="$dbl"/>|<xsl:value-of select="$top"/></res>
  </xsl:template>
</xsl:stylesheet>