<!-- Operators with something else than a name behind them. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="10000000000 div 1"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1 and(2)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1 or''"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="4 mod(3)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="8 div(2)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1div 2"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="(8)div -2"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
