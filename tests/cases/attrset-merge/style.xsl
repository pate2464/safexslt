<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="inc.xsl"/>
  <xsl:attribute-set name="s">
    <xsl:attribute name="a">FROM-MAIN</xsl:attribute>
  </xsl:attribute-set>
  <xsl:template match="/">
    <xsl:element name="e" use-attribute-sets="s"/>
  </xsl:template>
</xsl:stylesheet>