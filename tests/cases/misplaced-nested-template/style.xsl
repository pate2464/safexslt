<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">ok</xsl:template>
<xsl:template match="never"><xsl:template match="b">x</xsl:template></xsl:template>
</xsl:stylesheet>
