<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:choose><xsl:text>x</xsl:text><xsl:when test="true()">W</xsl:when></xsl:choose></out>
  </xsl:template>
</xsl:stylesheet>