<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text"/>
<xsl:key name="k" match="a" use="p"/>
<xsl:template match="l"><xsl:value-of select="count(key('k', q))"/>:<xsl:for-each select="key('k', q)"><xsl:value-of select="@n"/></xsl:for-each>:<xsl:value-of select="count(key('k', 'y'))"/>:<xsl:value-of select="sum(key('k', p | q)/@n)"/></xsl:template>
</xsl:stylesheet>
