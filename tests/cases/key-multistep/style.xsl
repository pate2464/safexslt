<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">

  <xsl:key name="k" match="div" use="@id"/>
  <xsl:key name="p:k" match="span" use="@id"/>

  <xsl:template match="/">
    <out>
      <xsl:apply-templates select="doc/div/span"/>
      <xsl:apply-templates select="doc/span"/>
    </out>
  </xsl:template>

  <xsl:template match="key('k','lookup')/span">SPAN</xsl:template>
  <xsl:template match="key('p:k','s1')">QUIRK</xsl:template>

</xsl:stylesheet>