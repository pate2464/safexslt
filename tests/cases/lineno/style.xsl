<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:saxon="http://icl.com/saxon"
    exclude-result-prefixes="saxon">
<xsl:output indent="yes"/>
<xsl:template match="/">
  <r>
    <fa><xsl:value-of select="function-available('saxon:line-number')"/></fa>
    <doc><xsl:value-of select="saxon:line-number(/doc)"/></doc>
    <elem><xsl:value-of select="saxon:line-number(/doc/elem)"/></elem>
    <attr><xsl:value-of select="saxon:line-number(/doc/elem/@attr)"/></attr>
    <comment><xsl:value-of select="saxon:line-number(/doc/elem/comment())"/></comment>
    <ns><xsl:value-of select="saxon:line-number(/doc/elem/namespace::*)"/></ns>
    <empty><xsl:value-of select="saxon:line-number(//nope)"/></empty>
    <min><xsl:value-of select="saxon:line-number(/doc/elem | /doc)"/></min>
  </r>
</xsl:template>
</xsl:stylesheet>