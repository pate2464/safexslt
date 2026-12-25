<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="exsl saxon">
<!-- A text without output escaping isn't counted with other texts. -->
<xsl:variable name="v">a<xsl:text disable-output-escaping="yes">&lt;</xsl:text>b<x/>c</xsl:variable>
<xsl:template match="/">
  <out><xsl:for-each select="exsl:node-set($v)/text()"><n><xsl:number/></n></xsl:for-each></out>
</xsl:template>
</xsl:stylesheet>
