<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><root><xsl:attribute name="a"><xsl:value-of select="doc/r"/>-</xsl:attribute><xsl:attribute name="b">plain</xsl:attribute></root></xsl:template>
</xsl:stylesheet>
