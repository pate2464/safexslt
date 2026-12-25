<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:key" match="item" use="@id"/>
  <xsl:template match="/"><xsl:apply-templates select="//item"/></xsl:template>
  <xsl:template match="item"><v xmlns:p="urn:site"><xsl:number level="any" count="item[key('p:k','2')]" from="doc"/></v></xsl:template>
</xsl:stylesheet>