<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output indent="yes"/>
<xsl:template match="/r">
  <out>
    <a><xsl:for-each select="i[position() &lt; 3]"><xsl:value-of select="concat(., '/', last(), ' ')"/></xsl:for-each></a>
    <a><xsl:for-each select="i[position() &lt;= 2.5]"><xsl:value-of select="concat(., '/', last(), ' ')"/></xsl:for-each></a>
    <a><xsl:for-each select="i[2.5 > position()]"><xsl:value-of select="concat(., '/', last(), ' ')"/></xsl:for-each></a>
    <a><xsl:for-each select="i[3 >= position()][last()]"><xsl:value-of select="concat(., '/', last(), ' ')"/></xsl:for-each></a>
    <a><xsl:for-each select="i[position() = 2] | i[4 = position()]"><xsl:value-of select="."/></xsl:for-each></a>
    <a><xsl:for-each select="i[position() != 2][position() &lt; 3]"><xsl:value-of select="."/></xsl:for-each></a>
    <a><xsl:value-of select="count(i[position() &lt; 0])"/>|<xsl:value-of select="count(i[position() &lt; 99999999999999])"/>|<xsl:value-of select="count(i[position() = 1.5])"/>|<xsl:value-of select="count(i[position() &lt; 3][position() = last()])"/></a>
    <a><xsl:for-each select="i[4]/preceding-sibling::i[position() &lt; 3] | i[2]/following::*[position() &lt;= 1]"><xsl:value-of select="."/></xsl:for-each></a>
    <a><xsl:for-each select="*/@*[position() &lt; 2]"><xsl:value-of select="."/></xsl:for-each></a>
    <a><xsl:for-each select="//i[position() &lt; 2]"><xsl:value-of select="."/></xsl:for-each></a>
    <a><xsl:for-each select="i[position() &lt; count(../*) - 3]"><xsl:value-of select="."/></xsl:for-each></a>
  </out>
</xsl:template>
</xsl:stylesheet>
