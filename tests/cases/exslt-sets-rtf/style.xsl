<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:exsl="http://exslt.org/common"
  xmlns:set="http://exslt.org/sets"
  exclude-result-prefixes="exsl set">

  <!-- the sets module's shapes the corpus does not cover. $n is an RTF (XPATH_XSLT_TREE) — xmlXPathPopNodeSet
       accepts it as its ONE container ref (xmlXPathStackIsNodeSet, xpathInternals.h:202-205;
       xmlXPathNewValueTree, variables.c:997). -->
  <xsl:variable name="n">
    <p>one</p>
    <p>two</p>
  </xsl:variable>

  <xsl:template match="/">
    <out>
      avail: <xsl:value-of select="function-available('set:distinct')"/>
      distinct-rtf: <xsl:value-of select="count(set:distinct($n))"/>
      intersection-self: <xsl:value-of select="count(set:intersection($n, $n))"/>
      difference-self: <xsl:value-of select="count(set:difference($n, $n))"/>
      has-same-self: <xsl:if test="set:has-same-node($n, $n)">yes</xsl:if>
      leading-frag-vs-rtf: <xsl:value-of select="count(set:leading(exsl:node-set($n)/p, $n))"/>
      trailing-frag: <xsl:value-of select="count(set:trailing(exsl:node-set($n)/p, (exsl:node-set($n)/p)[1]))"/>
      distinct-frag: <xsl:value-of select="count(set:distinct(exsl:node-set($n)/p))"/>
      distinct-values: <xsl:for-each select="set:distinct(//doc/*)"><xsl:value-of select="name()"/>.</xsl:for-each>
    </out>
  </xsl:template>

</xsl:stylesheet>