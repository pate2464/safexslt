<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="p:k" xmlns:p="urn:key" match="item" use="@id"/>
  <xsl:template match="/" xmlns:p="urn:site"><v><xsl:text>|</xsl:text><xsl:value-of select="count(key('p:k','2'))"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('k','2'))"/></v></xsl:template>
</xsl:stylesheet>