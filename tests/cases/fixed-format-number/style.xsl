<!-- Large whole numbers in format-number. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="format-number(12345678901234567890, '0')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(-1000000000000000000000000, '#,##0.0')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(4503599627370497, '0')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(1234567.891, '#,##0.00')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(9007199254740991, '0.00')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(0, '#')"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
