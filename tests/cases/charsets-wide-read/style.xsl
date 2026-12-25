<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output encoding="UTF-8" indent="yes"/>
  <xsl:template match="/">
    <read><xsl:for-each select="q/f"><t f="{.}"><xsl:value-of select="document(.)/a"/></t></xsl:for-each></read>
  </xsl:template>
</xsl:stylesheet>
