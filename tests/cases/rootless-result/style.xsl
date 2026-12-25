<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="allusers">
    <xsl:for-each select="user">
      <xsl:value-of select="uid"/><br/>
    </xsl:for-each>
  </xsl:template>
</xsl:stylesheet>