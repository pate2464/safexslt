<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:output method="text"/>
  <xsl:param name="p:q" select="'default'"/>
  <xsl:template match="/"><xsl:value-of select="$p:q"/></xsl:template>
</xsl:stylesheet>