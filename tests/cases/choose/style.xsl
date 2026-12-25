<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out>
      <xsl:choose>
        <xsl:when test="count(doc/item) &gt; 1">MANY<xsl:value-of select="count(doc/item)"/></xsl:when>
        <xsl:when test="count(doc/item) = 1">ONE</xsl:when>
        <xsl:otherwise>NONE</xsl:otherwise>
      </xsl:choose>
    </out>
  </xsl:template>
</xsl:stylesheet>