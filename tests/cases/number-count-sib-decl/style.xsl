<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:template match="/">
    <out><xsl:apply-templates select="b"/></out>
  </xsl:template>

  <xsl:template match="b">
    <xsl:for-each select="c">
      <n><xsl:number count="c[my:x]"/></n>
    </xsl:for-each>
  </xsl:template>

  <xsl:template match="z" xmlns:my="http://my/namespace">
    <sib/>
  </xsl:template>

</xsl:stylesheet>