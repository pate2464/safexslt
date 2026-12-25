<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

<!-- exsl:node-set wraps a non-node-set in a fragment whose one child is a TEXT node of the argument's string
     value (libexslt/common.c:38-51). -->

<xsl:variable name="tree"><a><b>text</b></a></xsl:variable>
<xsl:variable name="str" select="'fred'"/>

<xsl:template match="/">
  <out>
    <s><xsl:copy-of select="exsl:node-set('test')"/><xsl:value-of select="count(exsl:node-set('test'))"/></s>
    <n><xsl:value-of select="exsl:node-set(5)"/></n>
    <b><xsl:value-of select="exsl:node-set(true())"/></b>
    <p><xsl:value-of select="count(exsl:node-set(//a))"/></p>
    <r><xsl:value-of select="count(exsl:node-set($tree))"/></r>
    <w><xsl:value-of select="string(exsl:node-set($tree))"/></w>
  </out>
</xsl:template>

</xsl:stylesheet>