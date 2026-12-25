<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">
  <xsl:key name="p:" match="item" use="@id"/>
  <xsl:template match="/"><v><xsl:value-of select="count(key('p:','2'))"/><xsl:text>|</xsl:text><xsl:value-of select="key('p:','2')"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('p','2'))"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('p:','nope'))"/></v></xsl:template>
</xsl:stylesheet>