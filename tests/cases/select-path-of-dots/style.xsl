<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
  <xsl:for-each select="r">
    <xsl:text>&#10;/.//. :</xsl:text>
    <xsl:for-each select="/.//."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/././/. :</xsl:text>
    <xsl:for-each select="/././/."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/.//./. :</xsl:text>
    <xsl:for-each select="/.//./."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/.//.| :</xsl:text>
    <xsl:for-each select="/.//.|"><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/.//.|/r :</xsl:text>
    <xsl:for-each select="/.//.|/r"><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;//.|/.//. :</xsl:text>
    <xsl:for-each select="//.|/.//."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/r//.|/.//. :</xsl:text>
    <xsl:for-each select="/r//.|/.//."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/.//.|/. :</xsl:text>
    <xsl:for-each select="/.//.|/."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;/.//.|//b :</xsl:text>
    <xsl:for-each select="/.//.|//b"><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;//. :</xsl:text>
    <xsl:for-each select="//."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;.//. :</xsl:text>
    <xsl:for-each select=".//."><xsl:value-of select="concat(' ', name(), '#', count(preceding::node() | ancestor::node()))"/></xsl:for-each>
    <xsl:text>&#10;count(/.//.) : </xsl:text><xsl:value-of select="count(/.//.)"/>
    <xsl:variable name="v" select="/.//."/>
    <xsl:text>&#10;variable : </xsl:text><xsl:value-of select="count($v)"/>
  </xsl:for-each>
</xsl:template>
</xsl:stylesheet>
