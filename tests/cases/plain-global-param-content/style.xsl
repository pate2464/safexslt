<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:param name="p" select="1">child</xsl:param>
  <xsl:template match="/"><out><xsl:value-of select="$p"/></out></xsl:template>
</xsl:stylesheet>