<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">

  <xsl:template match="item" mode="">E</xsl:template>
  <xsl:template match="item" mode="xml:">X</xsl:template>
  <xsl:template match="item" mode="p:">P</xsl:template>
  <xsl:template match="item" mode=":m">M</xsl:template>
  <xsl:template match="item" mode="p:m">PM</xsl:template>

  <xsl:template match="/"><out/></xsl:template>

</xsl:stylesheet>