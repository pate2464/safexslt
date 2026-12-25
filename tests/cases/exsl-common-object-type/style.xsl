<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

<!-- exsl:object-type names the argument's XPath type; a result tree fragment is "RTF", not "node-set"
     (libexslt/common.c:75-92). -->

<xsl:variable name="tree"><a><b/></a></xsl:variable>

<xsl:template match="/">
  <out>
    <xsl:value-of select="exsl:object-type('fred')"/>;
    <xsl:value-of select="exsl:object-type(93.7)"/>;
    <xsl:value-of select="exsl:object-type(true())"/>;
    <xsl:value-of select="exsl:object-type(//a)"/>;
    <xsl:value-of select="exsl:object-type($tree)"/>;
    <!-- close: node-set RETYPES an RTF (extra.c:144-146) and passes a node-set through, so object-type of a
         node-set() result is always "node-set" — never "RTF". exsl:node-set('fred') is a TEXT-child fragment
         (common.c:38-51), also a node-set. -->
    <xsl:value-of select="exsl:object-type(exsl:node-set($tree))"/>;
    <xsl:value-of select="exsl:object-type(exsl:node-set(//a))"/>;
    <xsl:value-of select="exsl:object-type(exsl:node-set('fred'))"/>;
    <xsl:value-of select="function-available('exsl:node-set')"/>;
    <xsl:value-of select="function-available('exsl:object-type')"/>;
    <xsl:value-of select="function-available('exsl:jabberwocky')"/>;
    <xsl:value-of select="element-available('exsl:document')"/>;
  </out>
</xsl:template>

</xsl:stylesheet>