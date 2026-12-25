<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  xmlns:exsl="http://exslt.org/common"
  exclude-result-prefixes="str exsl">

  <!-- str:concat (strings.c:500-544) walks the node-set and concatenates xmlNodeGetContent per node (:533);
       an empty set answers the empty string (:517-521) and xmlXPathStackIsNodeSet accepts an RTF too
       (xpathInternals.h:202-205). -->
  <xsl:variable name="rtf">
    <p>one</p>
    <p>two</p>
  </xsl:variable>

  <xsl:template match="/">
    <out>
      avail: <xsl:value-of select="function-available('str:concat')"/>
      nodes:   [<xsl:value-of select="str:concat(//doc/*)"/>]
      attrs:   [<xsl:value-of select="str:concat(//@*)"/>]
      empty:   [<xsl:value-of select="str:concat(//nope)"/>]
      rtf:     [<xsl:value-of select="str:concat($rtf)"/>]
      rtf-np:  [<xsl:value-of select="str:concat(exsl:node-set($rtf))"/>]
      p-only:  [<xsl:value-of select="str:concat(//doc/p)"/>]
      len:     <xsl:value-of select="string-length(str:concat(//doc/*))"/>
    </out>
  </xsl:template>

</xsl:stylesheet>