<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text"/>
  <xsl:template match="/"><out>[<xsl:value-of select="system-property('p:vendor')"/>]</out></xsl:template>
  <xsl:template match="zz" xmlns:p="urn:p"/>
</xsl:stylesheet>