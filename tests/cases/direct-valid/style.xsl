<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- probes D15-D17 — the positive control: the DIRECT re-evaluation SUCCEEDS and the candidate is in the
       result node-set, so the custom template wins over the plain `a` one (priority 0.5 > 0). -->
  <xsl:template match="/"><r><xsl:apply-templates select="//a"/></r></xsl:template>
  <xsl:template match="a[generate-id()][1]">DIRECT</xsl:template>
  <xsl:template match="a">PLAIN</xsl:template>
</xsl:stylesheet>