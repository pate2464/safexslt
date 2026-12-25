<!-- Text before a parameter. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
hello <xsl:param name="p" select="1"/><b><xsl:value-of select="$p"/></b>
</xsl:template>
</xsl:stylesheet>
