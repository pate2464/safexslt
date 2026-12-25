<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <xsl:param name="p" select="'x'"><a/><b/></xsl:param>
  <out><xsl:value-of select="$p"/></out>
</xsl:template>
</xsl:stylesheet>