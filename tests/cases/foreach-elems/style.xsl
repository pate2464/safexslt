<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <list><xsl:for-each select="doc/item"><item n="{position()}"><xsl:value-of select="."/></item></xsl:for-each></list>
  </xsl:template>
</xsl:stylesheet>