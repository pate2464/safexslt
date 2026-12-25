<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- uri backslash -->
  <xsl:template match="/">
    <out><xsl:value-of select="document('sub\data.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>