<!-- The document node of a variable's tree: libxslt gives the one of the next tree the same id. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" exclude-result-prefixes="exsl">
<xsl:template match="/">
  <out>
    <xsl:for-each select="r/i">
      <xsl:variable name="v"><a><xsl:value-of select="."/></a></xsl:variable>
      <xsl:variable name="w">x<b/></xsl:variable>
      <i v="{generate-id(exsl:node-set($v))}" w="{generate-id(exsl:node-set($w))}" a="{generate-id(exsl:node-set($v)/a)}"/>
    </xsl:for-each>
    <xsl:call-template name="two">
      <xsl:with-param name="p"><p/></xsl:with-param>
      <xsl:with-param name="q"><q/></xsl:with-param>
    </xsl:call-template>
    <xsl:call-template name="two">
      <xsl:with-param name="p"><p/></xsl:with-param>
      <xsl:with-param name="q"><q/></xsl:with-param>
    </xsl:call-template>
  </out>
</xsl:template>
<xsl:template name="two">
  <xsl:param name="p"/>
  <xsl:param name="q"/>
  <two p="{generate-id(exsl:node-set($p))}" q="{generate-id(exsl:node-set($q))}"/>
</xsl:template>
</xsl:stylesheet>
