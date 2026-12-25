<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:variable name="v" select="'xmlns'"/><root><xsl:attribute name="{$v}">v</xsl:attribute></root></xsl:template>
</xsl:stylesheet>
