<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><xsl:number value="$nope"/><xsl:number value="key('a')"/><xsl:message>still here</xsl:message><xsl:value-of select="1"/></o></xsl:template>
</xsl:stylesheet>
