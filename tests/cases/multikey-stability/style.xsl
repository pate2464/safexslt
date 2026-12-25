<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><ul><xsl:apply-templates select="l/i"><xsl:sort select="v" order="descending"/><xsl:sort select="w"/></xsl:apply-templates></ul></xsl:template>
  <xsl:template match="i"><li><xsl:value-of select="w"/></li></xsl:template>
</xsl:stylesheet>