<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out>
      <u1><xsl:copy-of select="//a//.|//e//."/></u1>
      <u2><xsl:copy-of select="//a//.|//b"/></u2>
      <u3><xsl:copy-of select=".//a//.|.//b//."/></u3>
      <u4><xsl:copy-of select=".//a//.|."/></u4>
    </out>
  </xsl:template>
</xsl:stylesheet>