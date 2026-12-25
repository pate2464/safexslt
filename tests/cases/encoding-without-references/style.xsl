<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="es"/>
<xsl:template match="/">
<xsl:for-each select="//b"><xsl:document href="{@n}.txt" method="text" encoding="es"><xsl:value-of select="."/></xsl:document></xsl:for-each>
<xsl:value-of select="//b[1]"/></xsl:template>
</xsl:stylesheet>
