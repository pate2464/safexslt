<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- `n` is gathered by xsltGatherNamespaces, but format-number()'s third
       argument resolves its prefix with xmlSearchNs at the INSTRUCTION node
       (functions.c:652), where `n` is NOT declared -> the transform fails. -->
  <xsl:decimal-format xmlns:n="urn:m213c" name="n:fmt" decimal-separator="."/>
  <xsl:template match="/"><out><xsl:value-of select="format-number(1.5,'0.0','n:fmt')"/></out></xsl:template>
</xsl:stylesheet>