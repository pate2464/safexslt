<!-- A text with an exponent is no number. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="number('1e3')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number('2E-1')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="'1e3' = 1000"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="sum(//n)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number(' -5.25 ')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number('5.')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number('.5')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number('.')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="number('+5')"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
