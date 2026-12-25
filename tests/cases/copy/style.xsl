<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
  <xsl:template match="doc"><xsl:copy use-attribute-sets="s"><xsl:apply-templates/></xsl:copy></xsl:template>
</xsl:stylesheet>