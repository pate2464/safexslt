<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:al="urn:al">
  <xsl:namespace-alias stylesheet-prefix="al" result-prefix="#default"/>
  <xsl:template match="/"><x xmlns="urn:e"><xsl:apply-templates select="r"/></x></xsl:template>
  <xsl:template match="r"><al:o xmlns:q="q" t="1"><al:p/></al:o></xsl:template>
</xsl:stylesheet>
