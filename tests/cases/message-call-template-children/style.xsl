<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:q="urn:q">
<xsl:template match="/"><o><xsl:call-template name="t">text<q:el/><xsl:if test="1"/><xsl:text>a</xsl:text><xsl:with-param name="p" select="1"/><!-- c --><plain/></xsl:call-template></o></xsl:template>
<xsl:template name="t"><xsl:param name="p"/><xsl:value-of select="$p"/></xsl:template>
</xsl:stylesheet>
