<!-- Large and small numbers as text. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="1000000000000000000000"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="0.0000001"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="-0.00000000123"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="2147483648"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="9007199254740991"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="-9007199254740991"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1 div 300000"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="10000000000 div 7"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="0.1 + 0.2"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1 div 3"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="concat(3000000000, '!')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string-length(1000000000000)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="1 div 0"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="-0"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="0 div 0"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
