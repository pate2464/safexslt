<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="a"><xsl:attribute name="x">own</xsl:attribute></xsl:attribute-set>
  <xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="y">2</xsl:attribute><xsl:attribute name="x">used</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="b"/></xsl:template>
</xsl:stylesheet>