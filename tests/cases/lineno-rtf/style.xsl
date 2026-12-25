<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:saxon="http://icl.com/saxon"
    exclude-result-prefixes="saxon">
<xsl:output indent="yes"/>
<xsl:variable name="rtf"><xsl:text>x</xsl:text></xsl:variable>
<xsl:template match="/">
  <r><xsl:value-of select="saxon:line-number($rtf)"/></r>
</xsl:template>
</xsl:stylesheet>