<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="inc.xsl"/>
  <xsl:variable name="greeting">main-value</xsl:variable>
  <xsl:template match="/">
    <out><xsl:value-of select="$greeting"/></out>
  </xsl:template>
</xsl:stylesheet>