<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="dup" match="a" use="@n"/>
  <xsl:key name="dup" match="b" use="@n"/>
  <xsl:key name="dot" match="m" use="."/>
  <xsl:key name="alt" match="p | q" use="@n"/>

  <xsl:template match="/">
    <out>
      <xsl:for-each select="key('dup','1')">
        <e><xsl:value-of select="name()"/></e>
      </xsl:for-each>
      <xsl:for-each select="key('dup','2')">
        <e><xsl:value-of select="name()"/></e>
      </xsl:for-each>
      <xsl:for-each select="key('dot','M1')">
        <f><xsl:value-of select="name()"/></f>
      </xsl:for-each>
      <xsl:for-each select="key('alt','7')">
        <g><xsl:value-of select="name()"/></g>
      </xsl:for-each>
      <h><xsl:value-of select="count(key('dup','9'))"/></h>
    </out>
  </xsl:template>

</xsl:stylesheet>