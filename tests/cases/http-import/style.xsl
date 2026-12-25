<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- `xsl:import` resolves @href with xmlBuildURI (imports.c:135-136) against the import element's own
       xml:base chain. A scheme-bearing base keeps its authority, so the URI is `http://x/sub/imp.xsl` and the
       load fails ("xsl:import : unable to load ..."). -->
  <xsl:import xml:base="http://x/sub/" href="imp.xsl"/>
  <xsl:template match="/">
    <r>P</r>
  </xsl:template>
</xsl:stylesheet>