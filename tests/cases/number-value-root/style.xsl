<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:key">
  <xsl:key name="p:k" match="item" use="@id"/>
  <xsl:template match="/"><v><xsl:number value="count(key('p:k','2'))"/></v></xsl:template>
</xsl:stylesheet>