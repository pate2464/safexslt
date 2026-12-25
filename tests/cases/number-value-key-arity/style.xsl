<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="k" match="item" use="@id"/>
  <xsl:template match="/"><v><xsl:number value="count(key('k'))"/></v></xsl:template>
</xsl:stylesheet>