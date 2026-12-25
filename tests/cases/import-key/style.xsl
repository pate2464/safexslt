<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="inc.xsl"/>
  <xsl:template match="/">
    <out><xsl:value-of select="key('k','2')"/></out>
  </xsl:template>
</xsl:stylesheet>