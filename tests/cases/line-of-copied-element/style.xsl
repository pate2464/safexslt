<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="exsl saxon">
<xsl:output method="text"/>
<xsl:variable name="v"><lit u="1">text</lit><xsl:for-each select="//i"><xsl:copy><xsl:attribute name="a">1</xsl:attribute></xsl:copy></xsl:for-each>
  <xsl:copy-of select="//j"/><xsl:element name="made"/><xsl:comment>c</xsl:comment>
</xsl:variable>
<xsl:template match="/">
  <xsl:for-each select="exsl:node-set($v)//* | exsl:node-set($v)//@*"><xsl:value-of select="concat(name(), ':', saxon:line-number(), ' ')"/></xsl:for-each>
</xsl:template>
</xsl:stylesheet>
