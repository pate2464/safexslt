<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><ul><xsl:apply-templates select="nums/n"><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/><xsl:sort select="v"/></xsl:apply-templates></ul></xsl:template>
  <xsl:template match="n"><li><xsl:value-of select="v"/></li></xsl:template>
</xsl:stylesheet>