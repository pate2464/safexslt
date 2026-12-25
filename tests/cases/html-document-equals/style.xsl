<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- The whole of an HTML document is never equal to a text, though its elements are. -->
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="string(/ = 'ab')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string(/ != 'ab')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string(/* = 'ab')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string(/ = /*)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string(/ = /)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string(/ != /)"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
