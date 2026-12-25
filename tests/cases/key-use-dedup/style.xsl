<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- a node whose `use` yields the same value twice (union x|y|z with x=z=25) must be indexed under "25"
       ONCE — libxslt's xmlXPathNodeSetAdd prevents duplicates (xpath.c:2810-2814). Mirrors Xalan idkey59. -->
  <xsl:key name="coords" match="div" use="x | y | z"/>

  <xsl:template match="/">
    <out>
      <c25><xsl:value-of select="count(key('coords','25'))"/></c25>
      <t25><xsl:for-each select="key('coords','25')"><title><xsl:value-of select="title"/></title></xsl:for-each></t25>
      <c44><xsl:value-of select="count(key('coords','44'))"/></c44>
      <t44><xsl:for-each select="key('coords','44')"><title><xsl:value-of select="title"/></title></xsl:for-each></t44>
      <c39><xsl:value-of select="count(key('coords','39'))"/></c39>
      <t39><xsl:for-each select="key('coords','39')"><title><xsl:value-of select="title"/></title></xsl:for-each></t39>
    </out>
  </xsl:template>

</xsl:stylesheet>