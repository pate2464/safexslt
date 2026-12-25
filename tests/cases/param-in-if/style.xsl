<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc"><xsl:if test="true()">A<xsl:param name="p" select="'P'"/>B</xsl:if></xsl:template>
</xsl:stylesheet>