<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- s2: the `sjis` alias, text method (no declaration). -->
  <xsl:output method="text" encoding="sjis"/>
  <xsl:template match="/">
    <xsl:value-of select="//doc"/>
  </xsl:template>
</xsl:stylesheet>