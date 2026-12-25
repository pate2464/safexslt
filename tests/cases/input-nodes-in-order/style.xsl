<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="exsl saxon">
<xsl:output method="text"/>
<!-- libxml2 sorts the comment behind b before what is in b. -->
<xsl:template match="/">
  <xsl:for-each select="//d/ancestor-or-self::node() | //comment() | //d"><xsl:value-of select="concat(name(), '-', ., ' ')"/></xsl:for-each>
  <xsl:text>&#10;</xsl:text>
  <xsl:for-each select="//ancestor-or-self::node()"><xsl:value-of select="concat(name(), '-', ., ' ')"/></xsl:for-each>
</xsl:template>
</xsl:stylesheet>
