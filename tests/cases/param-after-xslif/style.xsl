<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc"><xsl:if test="true()">A</xsl:if><xsl:param name="p" select="'P'"/><xsl:value-of select="$p"/></xsl:template>
</xsl:stylesheet>