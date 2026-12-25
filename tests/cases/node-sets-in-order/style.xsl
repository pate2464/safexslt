<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" exclude-result-prefixes="exsl">
<xsl:output indent="yes"/>
<xsl:key name="k" match="*" use="@k"/>
<xsl:template match="/">
  <xsl:variable name="copy"><c n="c1" k="1"/><c n="c2" k="1"/></xsl:variable>
  <xsl:variable name="c" select="exsl:node-set($copy)/*"/>
  <out>
    <!-- Sets that are put together against the order of the document. -->
    <a><xsl:for-each select="//d | //b | //a | //d"><xsl:value-of select="@n"/>,</xsl:for-each></a>
    <a><xsl:for-each select="key('k', //d/@k) | key('k', '1') | //b"><xsl:value-of select="concat(@n, position())"/>,</xsl:for-each></a>
    <a><xsl:for-each select="//d/ancestor::* | //b/preceding::*"><xsl:value-of select="concat(@n, position())"/>,</xsl:for-each></a>
    <a><xsl:value-of select="//d[last()]/ancestor-or-self::*/@n"/>|<xsl:value-of select="(//d | //a)[2]/@n"/>|<xsl:value-of select="(//b/preceding-sibling::*)[1]/@n"/></a>
    <!-- With text, comments, attributes and namespaces among them. -->
    <a><xsl:for-each select="//d | //text() | //a | //comment() | //b/@n | //d/namespace::*"><xsl:value-of select="concat(name(), '=', ., ';')"/></xsl:for-each></a>
    <!-- Elements of two documents. -->
    <a><xsl:value-of select="count($c | //b)"/>|<xsl:for-each select="($c | $c[2] | $c[1])"><xsl:value-of select="@n"/>,</xsl:for-each></a>
    <a><xsl:for-each select="//*[@k]"><xsl:sort select="@k" order="descending"/><xsl:value-of select="@n"/>,</xsl:for-each></a>
  </out>
</xsl:template>
</xsl:stylesheet>
