<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="saxon">
<xsl:output method="text"/>
<xsl:template match="/">R=<xsl:value-of select="saxon:line-number()"/>
<xsl:apply-templates select="node()|@*"/>
</xsl:template>
<xsl:template match="*">E[<xsl:value-of select="name()"/>]=<xsl:value-of select="saxon:line-number()"/><xsl:apply-templates select="node()|@*"/>
</xsl:template>
<xsl:template match="text()">T[<xsl:value-of select="."/>]=<xsl:value-of select="saxon:line-number()"/>
</xsl:template>
<xsl:template match="comment()">C=<xsl:value-of select="saxon:line-number()"/>
</xsl:template>
<xsl:template match="processing-instruction()">P[<xsl:value-of select="name()"/>]=<xsl:value-of select="saxon:line-number()"/>
</xsl:template>
<xsl:template match="@*">A[<xsl:value-of select="name()"/>]=<xsl:value-of select="saxon:line-number()"/>
</xsl:template>
</xsl:stylesheet>