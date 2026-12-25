<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:for-each select="doc/item"><e><xsl:value-of select="concat(position(), '-', last(), '-', .)"/></e></xsl:for-each></out>
  </xsl:template>
</xsl:stylesheet>