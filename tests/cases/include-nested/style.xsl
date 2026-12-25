<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="page"><r>P1</r></xsl:template>
  <xsl:include href="inc1.xsl"/>
  <xsl:template match="page"><r>P2</r></xsl:template>
</xsl:stylesheet>