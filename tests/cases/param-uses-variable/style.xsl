<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:param name="p" select="'own'"/>
  <xsl:variable name="q" select="'q'"/>
  <xsl:template match="/"><o><xsl:value-of select="$p"/></o></xsl:template>
</xsl:stylesheet>
