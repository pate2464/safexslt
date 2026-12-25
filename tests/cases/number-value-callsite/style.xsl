<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:key" match="item" use="@id"/>
  <xsl:template match="/"><v xmlns:p="urn:site"><xsl:number value="count(key('p:k','2'))"/></v></xsl:template>
</xsl:stylesheet>