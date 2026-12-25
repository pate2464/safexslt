<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <xsl:text>done&#10;</xsl:text>
    <xsl:for-each select="//t">
      <xsl:document href="{@n}.txt" method="text" encoding="{@n}"><xsl:value-of select="."/></xsl:document>
    </xsl:for-each>
  </xsl:template>
</xsl:stylesheet>
