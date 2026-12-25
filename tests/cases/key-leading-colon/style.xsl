<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name=":x" match="item" use="@id"/>

  <xsl:template match="/">
    <out>
      <a><xsl:value-of select="count(key(':x','2'))"/></a>
      <b><xsl:value-of select="key(':x','2')"/></b>
      <c><xsl:value-of select="count(key(':x','nope'))"/></c>
    </out>
  </xsl:template>

</xsl:stylesheet>