<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- No declaration answers 'nope', so xsltDecimalFormatGetByQName returns
       NULL (xslt.c:388-408): xsltFormatNumberFunction pushes nothing and the
       expression evaluates to NULL -> the transform fails. -->
  <xsl:template match="/"><out><xsl:value-of select="format-number(1.5,'0.0','nope')"/></out></xsl:template>
</xsl:stylesheet>