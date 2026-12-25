<!-- An expression has no numbers with an exponent. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="/">
<xsl:value-of select="1e3 + 1"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
