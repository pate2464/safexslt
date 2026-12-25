<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
  <xsl:variable name="n" select="'s'"/>
  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="{$n}"/></xsl:template>
</xsl:stylesheet>