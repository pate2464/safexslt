<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="by-id" match="item" use="@id"/>
  <xsl:key name="rooted" match="/doc/item" use="@id"/>

  <xsl:template match="/">
    <out>
      <a><xsl:value-of select="key('by-id','2')"/></a>
      <b><xsl:value-of select="count(key('by-id','2'))"/></b>
      <c><xsl:value-of select="key('by-id','nope')"/></c>
      <d><xsl:value-of select="count(key('rooted','1'))"/></d>
      <e><xsl:value-of select="key('by-id', 'no')"/></e>
    </out>
  </xsl:template>

</xsl:stylesheet>