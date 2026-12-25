<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="" match="item" use="@id"/>

  <xsl:template match="/">
    <out>
      <a><xsl:value-of select="count(key('','2'))"/></a>
      <b>[<xsl:value-of select="key('','nope')"/>]</b>
    </out>
  </xsl:template>

</xsl:stylesheet>