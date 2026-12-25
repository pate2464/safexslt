<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc"><xsl:variable name="v"><xsl:param name="p" select="'P'"/></xsl:variable><xsl:value-of select="$v"/>END</xsl:template>
</xsl:stylesheet>