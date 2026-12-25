<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc">A<xsl:text><xsl:param name="p" select="'P'"/></xsl:text>B</xsl:template>
</xsl:stylesheet>