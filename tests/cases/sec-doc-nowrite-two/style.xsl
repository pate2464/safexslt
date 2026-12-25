<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out>hello</out>
    <xsl:document href="p1.xml">doc</xsl:document>
    <xsl:document href="p2.xml">second</xsl:document>
  </xsl:template>
</xsl:stylesheet>
