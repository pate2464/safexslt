<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc"><xsl:param name="p" select="'L'"/><xsl:if test="true()">A</xsl:if><xsl:param name="q" select="'M'"/><xsl:value-of select="$p"/>/<xsl:value-of select="$q"/></xsl:template>
</xsl:stylesheet>