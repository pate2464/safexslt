<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:variable name="f" select="'1. '"/>

<xsl:template match="/">
  <out>
    <a><xsl:number value="7" format="{$f}"/></a>
    <b><xsl:number value="5" format="{concat('0','1')}"/></b>
    <c><xsl:number value="5" format="{concat('1','. ')}"/></c>
    <d><xsl:number value="4" format="{'I'}"/></d>
  </out>
</xsl:template>

</xsl:stylesheet>