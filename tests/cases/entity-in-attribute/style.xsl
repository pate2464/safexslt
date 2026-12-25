<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:al="urn:al">
  <xsl:template match="/"><x><xsl:for-each select="//@*">[<xsl:value-of select="translate(., '&#9;&#10;&#13;', 'TNR')"/>]</xsl:for-each><xsl:copy-of select="r/*"/></x></xsl:template>
</xsl:stylesheet>
