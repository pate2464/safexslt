<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- The text around the digits belongs to Infinity too. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:decimal-format name="n" infinity="oo" minus-sign="~"/>
<xsl:template match="/">
<xsl:value-of select="format-number(1 div 0, '$0.0 EUR')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(-1 div 0, '$0')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(-1 div 0, '0;(0)')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(1 div 0, '0%')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(-1 div 0, '0 x', 'n')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(1 div 0, '0')"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
