<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- One byte that is no UTF-8 in an HTML file. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/">
<xsl:value-of select="//p[1]"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="//p[2]"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
