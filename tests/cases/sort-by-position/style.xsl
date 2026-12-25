<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:template match="l">
<xsl:for-each select="i"><xsl:sort select="@t"/><xsl:sort select="position()" data-type="number" order="descending"/><xsl:value-of select="concat(@t,@n,' ')"/></xsl:for-each>
<xsl:for-each select="i"><xsl:sort select="position()" data-type="number" order="descending"/><xsl:value-of select="concat(@t,@n,' ')"/></xsl:for-each>
<xsl:for-each select="i"><xsl:sort select="@t" order="descending"/><xsl:sort select="string-length(@t)"/><xsl:sort select="last() - position()" data-type="number"/><xsl:value-of select="concat(@t,@n,' ')"/></xsl:for-each>
</xsl:template>
</xsl:stylesheet>
