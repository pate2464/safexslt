<?xml version="1.0"?>
<!-- Functions that call themselves count the depth of the expressions they are called from. Beyond the limit the
     function gives no result, and the values around it go on. Windows stops at a lower depth than Linux. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions"
    xmlns:f="urn:f" extension-element-prefixes="func" exclude-result-prefixes="f">
  <xsl:output method="text"/>
  <func:function name="f:sum">
    <xsl:param name="k"/>
    <xsl:choose>
      <xsl:when test="$k = 0"><func:result select="0"/></xsl:when>
      <xsl:otherwise><func:result select="1 + f:sum($k - 1)"/></xsl:otherwise>
    </xsl:choose>
  </func:function>
  <xsl:template match="/">
    <xsl:value-of select="f:sum(300)"/>
    <xsl:text> end</xsl:text>
  </xsl:template>
</xsl:stylesheet>
