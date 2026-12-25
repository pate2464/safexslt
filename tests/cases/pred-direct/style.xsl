<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:key" match="item" use="@id"/>
  <xsl:template match="item[key('p:k','2')][1]" xmlns:p="urn:site"><hit/></xsl:template>
  <xsl:template match="/"><v><xsl:apply-templates select="//item"/></v></xsl:template>
</xsl:stylesheet>