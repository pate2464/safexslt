<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <res><xsl:call-template name="greet"><xsl:with-param name="who" select="'world'"/></xsl:call-template><xsl:call-template name="greet"/></res>
  </xsl:template>
  <xsl:template name="greet">
    <xsl:param name="who" select="'stranger'"/>
    <p>Hello <xsl:value-of select="$who"/></p>
  </xsl:template>
</xsl:stylesheet>