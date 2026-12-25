<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">
  <xsl:template match="/">
    <out>
      <xsl:variable name="v" select="'var'"/>
      <!-- skip road: no function, no prefixed name — the variable still resolves -->
      <a><xsl:value-of select="$v"/></a>
      <!-- skip road: plain node path -->
      <b><xsl:value-of select="//item"/></b>
      <!-- function road: the resolver is built for the call -->
      <c><xsl:value-of select="concat($v,'!')"/></c>
      <!-- install road: the prefixed node test resolves through the compiled ns list -->
      <d><xsl:value-of select="//p:mark"/></d>
      <!-- both roads: a function whose argument carries a prefixed node test -->
      <e><xsl:value-of select="count(//p:mark)"/></e>
    </out>
  </xsl:template>
</xsl:stylesheet>