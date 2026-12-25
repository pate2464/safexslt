<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="exsl saxon">
<xsl:output method="text"/>
<!-- A text, comment or processing instruction behind an element with content, in a tree that the stylesheet makes. -->
<xsl:variable name="v"><c><k/><k>1</k></c>text<d><e/></d><xsl:comment>c</xsl:comment><xsl:copy-of select="/"/></xsl:variable>
<xsl:template match="/">
  <xsl:for-each select="exsl:node-set($v)//node()"><xsl:value-of select="concat(name(), '-', ., ' ')"/></xsl:for-each>
  <xsl:text>&#10;</xsl:text>
  <xsl:for-each select="exsl:node-set($v)//k | exsl:node-set($v)//text() | exsl:node-set($v)//comment()"><xsl:value-of select="concat(name(), '-', ., ' ')"/></xsl:for-each>
</xsl:template>
</xsl:stylesheet>
