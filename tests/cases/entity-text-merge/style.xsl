<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:saxon="http://icl.com/saxon"
    exclude-result-prefixes="saxon">
<xsl:output method="text"/>
<xsl:template match="/">R=[<xsl:value-of select="saxon:line-number(/r)"/>]
DOC=[<xsl:value-of select="saxon:line-number(/r/doc)"/>]
D2=[<xsl:value-of select="saxon:line-number(/r/doc2)"/>]
COUNT=[<xsl:value-of select="count(//text())"/>]
<xsl:apply-templates select="//text()"/>
</xsl:template>
<xsl:template match="text()">F[<xsl:value-of select="saxon:line-number(.)"/>]C[<xsl:value-of select="."/>]#
</xsl:template>
</xsl:stylesheet>