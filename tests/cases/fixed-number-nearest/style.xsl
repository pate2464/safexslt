<!-- Numbers with many digits are read as the nearest number. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="round(0.49999999999999994)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="round(number('0.49999999999999994'))"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="0.49999999999999994 &lt; 0.5"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="round(-0.2)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="round(2.5)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="round(-2.5)"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
