<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- A plain-text letter: words wrapped at 40 characters by a recursive template. -->
<xsl:output method="text" encoding="ISO-8859-1"/>
<xsl:param name="width" select="40"/>
<xsl:template match="/letter">
  <xsl:value-of select="concat('To: ', translate(to, 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'), '&#10;&#10;')"/>
  <xsl:for-each select="p">
    <xsl:call-template name="wrap"><xsl:with-param name="words" select="concat(normalize-space(.), ' ')"/></xsl:call-template>
    <xsl:text>&#10;&#10;</xsl:text>
  </xsl:for-each>
</xsl:template>
<xsl:template name="wrap">
  <xsl:param name="words"/><xsl:param name="used" select="0"/>
  <xsl:if test="$words != ''">
    <xsl:variable name="word" select="substring-before($words, ' ')"/>
    <xsl:variable name="long" select="$used + 1 + string-length($word) &gt; $width"/>
    <xsl:choose>
      <xsl:when test="$used = 0"/>
      <xsl:when test="$long"><xsl:text>&#10;</xsl:text></xsl:when>
      <xsl:otherwise><xsl:text> </xsl:text></xsl:otherwise>
    </xsl:choose>
    <xsl:value-of select="$word"/>
    <xsl:call-template name="wrap">
      <xsl:with-param name="words" select="substring-after($words, ' ')"/>
      <xsl:with-param name="used" select="($used * not($long)) + string-length($word) + ($used != 0 and not($long))"/>
    </xsl:call-template>
  </xsl:if>
</xsl:template>
</xsl:stylesheet>
