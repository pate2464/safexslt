<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text" encoding="UTF-8"/>
  <xsl:template match="/">
    <xsl:for-each select="d/g">
      <xsl:variable name="l" select="@l"/>
      <xsl:value-of select="concat($l, ':')"/>
      <xsl:for-each select="i"><xsl:sort lang="{$l}"/>[<xsl:value-of select="."/>]</xsl:for-each>
      <xsl:text>&#10;</xsl:text>
    </xsl:for-each>
  </xsl:template>
</xsl:stylesheet>
