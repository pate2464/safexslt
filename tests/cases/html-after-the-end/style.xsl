<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:al="urn:al">
  <xsl:output method="html" indent="no"/>
  <xsl:template match="/"><x><xsl:for-each select="//*"><xsl:value-of select="concat(count(ancestor::*), name(), ' ')"/></xsl:for-each><xsl:copy-of select="."/></x></xsl:template>
</xsl:stylesheet>
