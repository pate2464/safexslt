<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:variable name="v" select="'dyn'"/><root><xsl:processing-instruction name="{$v}">x</xsl:processing-instruction></root></xsl:template>
</xsl:stylesheet>