<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:outer" match="item" use="'x'"/>
  <xsl:key name="p:k" xmlns:p="urn:inner" match="item" use="'y'"/>
  <xsl:template match="/"><v xmlns:p="urn:outer"><w xmlns:p="urn:inner"><xsl:value-of select="count(key('p:k','x'))"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('p:k','y'))"/></w></v></xsl:template>
</xsl:stylesheet>