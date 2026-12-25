<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:saxon="http://icl.com/saxon">
<!-- The line of a text is the one where it ends. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/"><xsl:for-each select="d//text()"><xsl:value-of select="saxon:line-number()"/><xsl:text>&#10;</xsl:text></xsl:for-each></xsl:template>
</xsl:stylesheet>
