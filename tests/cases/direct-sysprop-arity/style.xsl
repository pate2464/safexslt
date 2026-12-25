<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- system-property()'s arity error inside a DIRECT (consecutive-predicate) pattern → xsltTransformError →
       the oracle FAILS. -->
  <xsl:template match="/"><r><xsl:apply-templates select="//a"/></r></xsl:template>
  <xsl:template match="a[system-property()][1]">DIRECT</xsl:template>
  <xsl:template match="a">PLAIN</xsl:template>
</xsl:stylesheet>