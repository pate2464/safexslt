<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="page"><r>BEFORE</r></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>AFTER</r></xsl:template>
</xsl:stylesheet>