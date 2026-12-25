<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><xsl:apply-templates select="@*"/></xsl:template>
  <xsl:template match="@*"><xsl:value-of select="'P'"/></xsl:template>
</xsl:stylesheet>