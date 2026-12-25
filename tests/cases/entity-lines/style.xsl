<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:saxon="http://icl.com/saxon"
    exclude-result-prefixes="saxon">
<xsl:output method="text"/>
<xsl:template match="/">DOC=[<xsl:value-of select="saxon:line-number(/doc)"/>]
COUNT=[<xsl:value-of select="count(//text())"/>]
<xsl:apply-templates select="//*|//comment()|//processing-instruction()|//@*"/>
<xsl:apply-templates select="//text()"/>
</xsl:template>
<xsl:template match="*">X[<xsl:value-of select="name()"/>]L[<xsl:value-of select="saxon:line-number(.)"/>]
</xsl:template>
<xsl:template match="comment()">C[<xsl:value-of select="saxon:line-number(.)"/>]
</xsl:template>
<xsl:template match="processing-instruction()">P[<xsl:value-of select="saxon:line-number(.)"/>]
</xsl:template>
<xsl:template match="@*">A[<xsl:value-of select="name()"/>]L[<xsl:value-of select="saxon:line-number(.)"/>]
</xsl:template>
<xsl:template match="text()">F[<xsl:value-of select="saxon:line-number(.)"/>]C[<xsl:value-of select="normalize-space(.)"/>]#
</xsl:template>
</xsl:stylesheet>