<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:for-each select="doc/row"><r n="{position()}"><xsl:for-each select="cell"><c><xsl:value-of select="concat(position(), '=', .)"/></c></xsl:for-each></r></xsl:for-each></out>
  </xsl:template>
</xsl:stylesheet>