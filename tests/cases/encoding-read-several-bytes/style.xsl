<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text" encoding="UTF-8"/>
  <xsl:template match="/">
    <xsl:for-each select="//f"><xsl:value-of select="concat(@h, ' ', document(@h)/*, '&#10;')"/></xsl:for-each>
  </xsl:template>
</xsl:stylesheet>
