<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output indent="yes"/>
<!-- id() looks in the document of the context node, a pattern in the node's own document -->
<xsl:template match="/">
  <out>
    <here><xsl:value-of select="id('x')"/></here>
    <xsl:for-each select="document('other.xml')">
      <there one="{id('x')}" two="{count(id('x y'))}" none="{count(id('only-here'))}" nodes="{name(id(//ref))}"/>
      <xsl:for-each select="//item[id('x')/@k = @k]"><same><xsl:value-of select="."/></same></xsl:for-each>
    </xsl:for-each>
    <in-predicate><xsl:value-of select="count(document('other.xml')//item[id('only-here')])"/>,<xsl:value-of select="count(document('other.xml')//item[id('y')])"/></in-predicate>
    <xsl:apply-templates select="//item | document('other.xml')//item"/>
  </out>
</xsl:template>
<xsl:template match="item"><plain><xsl:value-of select="."/></plain></xsl:template>
<xsl:template match="id('x')"><by-id><xsl:value-of select="."/></by-id></xsl:template>
</xsl:stylesheet>
