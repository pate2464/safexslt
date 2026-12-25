<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output encoding="ibm16804"/>
<xsl:template match="/"><xsl:document href="utf8.txt" method="text"><xsl:value-of select="A"/></xsl:document><xsl:copy-of select="."/></xsl:template>
</xsl:stylesheet>
