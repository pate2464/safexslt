<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="idkey" match="div" use="@id"/>

  <xsl:template match="/">
    <out>
      <xsl:apply-templates select="doc/div"/>
    </out>
  </xsl:template>

  <xsl:template match="key('idkey','lookup')">KEYMATCH</xsl:template>
  <xsl:template match="*">GENERIC</xsl:template>

</xsl:stylesheet>