<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select="v"/><xsl:with-param name="p" select="'PASSED'"/></xsl:apply-templates></xsl:template>
  <xsl:template match="i"><xsl:param name="p" select="'DEFAULT'"/>[<xsl:value-of select="$p"/>]</xsl:template>
</xsl:stylesheet>