<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:key" match="item" use="@id"/>
  <xsl:variable name="v" xmlns:p="urn:var"/>
  <xsl:template match="/"><v><xsl:value-of select="count(key('p:k','2'))"/></v></xsl:template>
</xsl:stylesheet>