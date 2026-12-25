<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s1"><xsl:attribute name="a">1</xsl:attribute></xsl:attribute-set>
  <xsl:attribute-set name="s2"><xsl:attribute name="b">2</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="s1 s2"/></xsl:template>
</xsl:stylesheet>